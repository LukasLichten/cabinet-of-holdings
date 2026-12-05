# Cabinet of Holdings
Store your Assets, STLs, Instruction Manuals, Projects in one local Cabinet, 
and find them when you need them.

## Features
Tired of sorting Assets into subfolders, and still not finding them when you need them? 
Not to mention when they consit out of multiple parts, 
and the instructions are probably the first to get lost...  

The Cabinet of Holdings is a self hosted solution to this.
It groups all Files of an Asset together, allows you to quickly browse and find 
your things with preview images and full text search.  
And your files are still just stored in folders, so migrating in or out 
and your usual backup routine (I hope you do backups, right ;) )

## Deployment
This software is designed to be launched via Docker

*WIP Launch command*

It is recommended to use a bind mount for the main volume, 
so you can easily backup/use the files.  
In personal deployment I (will be) using it deployed in k3s (kubernetes) 
mounting in the folder of the samba share directly.

Generally recommended to deploy on a NAS with redundant disks and regular backups, 
as this software is only for administrating your assets, 
it does not keep them save from hardware issues or 'Error-40' misstakes.

## Development

Tech Stack:
- Rust Backend
  - Axum
  - tokio
  - SQLx
- sqlite
- *WIP: Frontend Single Page App*
  - *WIP: In release build it gets bundled and the assets served by the Rust Backend*



### AI Usage
This project is developed with use of Qwen-4. 
Humans are responsible for the output of their AI, and (vaguely) understand their output.  
I reserve the right to close PRs on the ground of pure slop.

## Warenty/License
This project is licensed under MIT, and as such the software is provided as-is, without any Warrenty.  

