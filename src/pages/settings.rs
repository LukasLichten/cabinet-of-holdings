use std::sync::Arc;

use axum::{
    Extension, Form,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use maud::html;
use tower_sessions::Session;
use uuid::Uuid;

use crate::AppState;
use crate::components::{authed_page, redirect_generator};
use crate::db::Role;
use crate::security_config::{AuthedUser, hash_password, verify_password};

/// Users shown per page in the admin user list.
const PER_PAGE: u32 = 25;

/// Query parameters accepted by `GET /settings`.
#[derive(serde::Deserialize, Default)]
pub struct SettingsQuery {
    /// Name search for the admin user list.
    #[serde(default)]
    pub q: Option<String>,
    /// Sort order for the admin user list: `name`, `role` or `created`.
    #[serde(default)]
    pub sort: Option<String>,
    /// 1-based page number for the admin user list.
    #[serde(default)]
    pub page: Option<u32>,
    /// Server-set success message key (see [`notice_message`]).
    #[serde(default)]
    pub notice: Option<String>,
    /// Server-set error message key (see [`error_message`]).
    #[serde(default)]
    pub error: Option<String>,
}

/// Renders the settings page: own-account management for every user,
/// plus the admin section (registrations toggle and user management)
/// for admins.
///
/// `GET /settings`
pub async fn settings_page(
    State(state): State<Arc<AppState>>,
    session: Session,
    Query(query): Query<SettingsQuery>,
) -> impl IntoResponse {
    // Data for the admin section; failures degrade to an empty list
    // (the page handler below still verifies the session).
    let registrations_enabled = state.db.registration_enabled().await.unwrap_or(true);
    let admin_count = state.db.count_admins().await.unwrap_or(0);

    let sort = match query.sort.as_deref() {
        Some("role") => "role",
        Some("created") => "created",
        _ => "name",
    };
    let page = query.page.unwrap_or(1).max(1);
    let user_page = match state
        .db
        .list_users(query.q.as_deref(), sort, page, PER_PAGE)
        .await
    {
        Ok(user_page) => user_page,
        Err(e) => {
            tracing::error!("user list failed: {}", e);
            crate::db::UserPage {
                users: Vec::new(),
                total: 0,
            }
        }
    };

    let users = user_page.users;
    let total = user_page.total;
    let total_pages = total.saturating_sub(1) / u64::from(PER_PAGE) + 1;

    authed_page(&state, "Settings", Some("/room"), "/settings", session, move |user: AuthedUser| {
        let is_last_admin = user.role == Role::Admin && admin_count <= 1;
        let notice = query.notice.as_deref().and_then(notice_message);
        let error = query.error.as_deref().and_then(error_message);

        html! {
            @if let Some(notice) = notice {
                p.notice { (notice) }
            }
            @if let Some(error) = error {
                p.error { (error) }
            }

            section.card {
                h2 { "Your Account" }
                p.muted {
                    "Logged in as " (user.username.as_str()) " (" (user.role.as_str()) ")"
                }

                form method="post" action="/settings/password" {
                    label for="current-password" { "Current Password" }
                    input id="current-password" type="password" name="current_password"
                        required autocomplete="current-password";

                    label for="new-password" { "New Password" }
                    input id="new-password" type="password" name="new_password"
                        required autocomplete="new-password";

                    button type="submit" { "Change Password" }
                }

                @if is_last_admin {
                    p.muted { "You are the last administrator — your account cannot be deleted." }
                } @else {
                    form method="post" action="/settings/account"
                        onsubmit="return confirm('Delete your account? This cannot be undone.');" {
                        button type="submit" class="danger" { "Delete Account" }
                    }
                }
            }

            @if user.role == Role::Admin {
                section.card {
                    h2 { "Administration" }

                    form method="post" action="/settings/registration" {
                        label {
                            @if registrations_enabled {
                                input type="checkbox" name="enabled" value="true" checked;
                            } @else {
                                input type="checkbox" name="enabled" value="true";
                            }
                            " Allow new registrations"
                        }
                        button type="submit" { "Save" }
                    }

                    h3 { "Create User" }

                    form.inline-form method="post" action="/settings/users/create" {
                        input type="text" name="username" placeholder="Username" required
                            autocomplete="off";
                        input type="password" name="password" placeholder="Password" required
                            autocomplete="new-password";
                        button type="submit" { "Create" }
                    }

                    h3 { "Users" }

                    form.inline-form method="get" action="/settings" {
                        input type="text" name="q" placeholder="Search by name…"
                            value=(query.q.as_deref().unwrap_or(""));

                        select name="sort" aria-label="Sort users by" {
                            @for (value, label) in [("name", "Name"), ("role", "Role"), ("created", "Creation")] {
                                @if sort == value {
                                    option value=(value) selected { (label) }
                                } @else {
                                    option value=(value) { (label) }
                                }
                            }
                        }

                        button type="submit" { "Apply" }
                    }

                    table.user-table {
                        thead {
                            tr {
                                th { "Username" }
                                th { "Role" }
                                th { "Actions" }
                            }
                        }
                        tbody {
                            @for u in users.iter() {
                                tr {
                                    td { (u.username.as_str()) }
                                    td { span.role-badge role=(u.role.as_str()) { (u.role.as_str()) } }
                                    td.user-actions {
                                        form.inline-form method="post" action="/settings/users/role" {
                                            input type="hidden" name="user_id" value=(u.id.to_string());
                                            @if u.role == Role::Admin {
                                                input type="hidden" name="role" value="User";
                                                button type="submit" class="small" { "Demote" }
                                            } @else {
                                                input type="hidden" name="role" value="Admin";
                                                button type="submit" class="small" { "Promote" }
                                            }
                                        }
                                        form.inline-form method="post" action="/settings/users/password" {
                                            input type="hidden" name="user_id" value=(u.id.to_string());
                                            input type="password" name="password"
                                                placeholder="New password" required
                                                autocomplete="new-password";
                                            button type="submit" class="small" { "Set Password" }
                                        }
                                        form.inline-form method="post" action="/settings/users/delete"
                                            onsubmit="return confirm('Delete this account? This cannot be undone.');" {
                                            input type="hidden" name="user_id" value=(u.id.to_string());
                                            button type="submit" class="small danger" { "Delete" }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    div.pagination {
                        @if page > 1 {
                            a.button.small href=(settings_link(query.q.as_deref(), sort, page - 1)) { "← Prev" }
                        }
                        span.muted { "Page " (page) " of " (total_pages.max(1)) }
                        @if u64::from(page) < total_pages {
                            a.button.small href=(settings_link(query.q.as_deref(), sort, page + 1)) { "Next →" }
                        }
                    }
                }
            }
        }
    })
    .await
}

/// Form body of `POST /settings/password`.
#[derive(serde::Deserialize)]
pub(crate) struct ChangePasswordForm {
    current_password: String,
    new_password: String,
}

/// Changes the password of the logged-in user.
///
/// `POST /settings/password`
pub async fn change_password(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<ChangePasswordForm>,
) -> impl IntoResponse {
    if form.new_password.is_empty() {
        return Redirect::to("/settings?error=password-empty");
    }

    let record = match state.db.get_user_by_id(user.id).await {
        Ok(Some(record)) => record,
        Ok(None) => return Redirect::to("/login?redirect=%2Fsettings"),
        Err(e) => {
            tracing::error!("user lookup failed: {}", e);
            return Redirect::to("/settings?error=internal");
        }
    };

    if !verify_password(&form.current_password, &record.password_hash) {
        return Redirect::to("/settings?error=password-wrong");
    }

    let password_hash = match hash_password(&form.new_password) {
        Ok(hash) => hash,
        Err(e) => {
            tracing::error!("password hashing failed: {}", e);
            return Redirect::to("/settings?error=internal");
        }
    };

    match state.db.set_user_password(user.id, &password_hash).await {
        Ok(true) => Redirect::to("/settings?notice=password-updated"),
        Ok(false) => Redirect::to("/settings?error=internal"),
        Err(e) => {
            tracing::error!("password update failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Deletes the logged-in user's own account (refused for the last admin)
/// and ends the session.
///
/// `POST /settings/account`
pub async fn delete_own_account(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    session: Session,
) -> impl IntoResponse {
    match state.db.delete_user(user.id).await {
        Ok(true) => {
            session.delete().await.ok();
            Redirect::to("/")
        }
        Ok(false) => Redirect::to("/settings?error=last-admin"),
        Err(e) => {
            tracing::error!("account deletion failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Form body of `POST /settings/registration`.
#[derive(serde::Deserialize)]
pub(crate) struct RegistrationForm {
    /// Present (and `"true"`) when the checkbox is checked.
    enabled: Option<String>,
}

/// Opens or closes new registrations (admin only).
///
/// `POST /settings/registration`
pub async fn set_registration_enabled(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<RegistrationForm>,
) -> impl IntoResponse {
    if user.role != Role::Admin {
        return Redirect::to("/settings?error=forbidden");
    }

    let enabled = form.enabled.as_deref() == Some("true");
    match state.db.set_registration_enabled(enabled).await {
        Ok(()) if enabled => Redirect::to("/settings?notice=registration-enabled"),
        Ok(()) => Redirect::to("/settings?notice=registration-disabled"),
        Err(e) => {
            tracing::error!("registration setting update failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Form body of `POST /settings/users/create`.
#[derive(serde::Deserialize)]
pub(crate) struct CreateUserForm {
    username: String,
    password: String,
}

/// Creates a new user account (admin only).
///
/// Unlike public registration, this is not affected by the
/// registration-open setting and always creates a regular `User`
/// (admins can promote the account afterwards).
///
/// `POST /settings/users/create`
pub async fn admin_create_user(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<CreateUserForm>,
) -> impl IntoResponse {
    if user.role != Role::Admin {
        return Redirect::to("/settings?error=forbidden");
    }

    let username = form.username.trim();
    if username.is_empty() {
        return Redirect::to("/settings?error=username-empty");
    }
    if form.password.is_empty() {
        return Redirect::to("/settings?error=password-empty");
    }

    match state.db.get_user_by_username(username).await {
        Ok(Some(_)) => return Redirect::to("/settings?error=username-taken"),
        Ok(None) => {}
        Err(e) => {
            tracing::error!("user lookup failed: {}", e);
            return Redirect::to("/settings?error=internal");
        }
    }

    let password_hash = match hash_password(&form.password) {
        Ok(hash) => hash,
        Err(e) => {
            tracing::error!("password hashing failed: {}", e);
            return Redirect::to("/settings?error=internal");
        }
    };

    match state
        .db
        .create_user_with_role(Uuid::new_v4(), username, &password_hash, Role::User)
        .await
    {
        Ok(()) => Redirect::to("/settings?notice=user-created"),
        Err(e) => {
            tracing::error!("user insert failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Form body of `POST /settings/users/password`.
#[derive(serde::Deserialize)]
pub(crate) struct AdminPasswordForm {
    user_id: String,
    password: String,
}

/// Sets the password of any user (admin only).
///
/// `POST /settings/users/password`
pub async fn admin_set_password(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<AdminPasswordForm>,
) -> impl IntoResponse {
    if user.role != Role::Admin {
        return Redirect::to("/settings?error=forbidden");
    }

    let target = match Uuid::parse_str(&form.user_id) {
        Ok(id) => id,
        Err(_) => return Redirect::to("/settings?error=user-not-found"),
    };

    if form.password.is_empty() {
        return Redirect::to("/settings?error=password-empty");
    }

    let password_hash = match hash_password(&form.password) {
        Ok(hash) => hash,
        Err(e) => {
            tracing::error!("password hashing failed: {}", e);
            return Redirect::to("/settings?error=internal");
        }
    };

    match state.db.set_user_password(target, &password_hash).await {
        Ok(true) => Redirect::to("/settings?notice=password-set"),
        Ok(false) => Redirect::to("/settings?error=user-not-found"),
        Err(e) => {
            tracing::error!("password update failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Form body of `POST /settings/users/delete`.
#[derive(serde::Deserialize)]
pub(crate) struct AdminDeleteForm {
    user_id: String,
}

/// Deletes another user (admin only; the last admin cannot be deleted).
///
/// `POST /settings/users/delete`
pub async fn admin_delete_user(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<AdminDeleteForm>,
) -> impl IntoResponse {
    if user.role != Role::Admin {
        return Redirect::to("/settings?error=forbidden");
    }

    let target = match Uuid::parse_str(&form.user_id) {
        Ok(id) => id,
        Err(_) => return Redirect::to("/settings?error=user-not-found"),
    };

    match state.db.delete_user(target).await {
        Ok(true) => Redirect::to("/settings?notice=user-deleted"),
        Ok(false) => Redirect::to("/settings?error=last-admin"),
        Err(e) => {
            tracing::error!("user deletion failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Form body of `POST /settings/users/role`.
#[derive(serde::Deserialize)]
pub(crate) struct AdminRoleForm {
    user_id: String,
    role: String,
}

/// Promotes or demotes a user (admin only; the last admin cannot be demoted).
///
/// `POST /settings/users/role`
pub async fn admin_set_role(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthedUser>,
    Form(form): Form<AdminRoleForm>,
) -> impl IntoResponse {
    if user.role != Role::Admin {
        return Redirect::to("/settings?error=forbidden");
    }

    let target = match Uuid::parse_str(&form.user_id) {
        Ok(id) => id,
        Err(_) => return Redirect::to("/settings?error=user-not-found"),
    };

    let role = match Role::parse(&form.role) {
        Some(role) => role,
        None => return Redirect::to("/settings?error=user-not-found"),
    };

    match state.db.set_user_role(target, role).await {
        Ok(true) => Redirect::to("/settings?notice=role-updated"),
        Ok(false) => Redirect::to("/settings?error=last-admin"),
        Err(e) => {
            tracing::error!("role update failed: {}", e);
            Redirect::to("/settings?error=internal")
        }
    }
}

/// Maps a server-set notice key to its message. Unknown keys are ignored.
fn notice_message(key: &str) -> Option<&'static str> {
    Some(match key {
        "password-updated" => "Password updated.",
        "password-set" => "Password set.",
        "role-updated" => "Role updated.",
        "user-created" => "User created.",
        "user-deleted" => "User deleted.",
        "registration-enabled" => "Registrations are now enabled.",
        "registration-disabled" => "Registrations are now disabled.",
        _ => return None,
    })
}

/// Maps a server-set error key to its message. Unknown keys are ignored.
fn error_message(key: &str) -> Option<&'static str> {
    Some(match key {
        "password-empty" => "Password must not be empty.",
        "username-empty" => "Username must not be empty.",
        "username-taken" => "That username is already taken.",
        "password-wrong" => "Current password is incorrect.",
        "last-admin" => "That is not allowed: this is the last administrator.",
        "forbidden" => "You are not allowed to do that.",
        "user-not-found" => "User not found.",
        "internal" => "Something went wrong, please try again.",
        _ => return None,
    })
}

/// Builds a `/settings` link keeping the search and sort, with a new page.
fn settings_link(search: Option<&str>, sort: &str, page: u32) -> String {
    let mut link = String::from("/settings?sort=");
    link.push_str(sort);
    if let Some(q) = search.filter(|q| !q.is_empty()) {
        link.push_str("&q=");
        link.push_str(&redirect_generator(q));
    }
    link.push_str("&page=");
    link.push_str(&page.to_string());
    link
}