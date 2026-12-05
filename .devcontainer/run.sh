#!/bin/bash

DEVCONTAINER_PATH=$(dirname "$0")

# Load environment variables from .devcontainer/.env if it exists
if [ -f $DEVCONTAINER_PATH/.env ]; then
    set -a
    source $DEVCONTAINER_PATH/.env
    set +a
fi

CONTAINER_NAME="pi-sandbox-${DEVCONTAINER_PROJECT:-0}"
IMAGE_NAME="pi-sandbox:std"

echo "Starting container: ${CONTAINER_NAME}..."

# Stop and remove existing container if running
docker stop "${CONTAINER_NAME}"
docker rm "${CONTAINER_NAME}" 2>/dev/null

# Run the container
docker run -it \
  --name "${CONTAINER_NAME}" \
  --add-host "host.docker.internal:host-gateway" \
  -e LLAMA_BASE_URL="${LLAMA_BASE_URL:-http://host.docker.internal:9931}" \
  -e LLAMA_API_KEY="${LLAMA_API_KEY}" \
  -v "${DEVCONTAINER_PATH}/..:/workspace" \
  -v "${CONTAINER_NAME}_pi-agent-home:/home/node/.pi/agent" \
  "${IMAGE_NAME}"

docker rm "${CONTAINER_NAME}" 2>/dev/null
echo "Container ${CONTAINER_NAME} closed"
