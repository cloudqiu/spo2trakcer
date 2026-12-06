# Repository guidance

This project tracks one person's manually entered SpO₂ and heart rate across four daily checkpoints. Several Android phones can record readings offline. An on-demand Rust backend receives them over the LAN and supports human reconciliation and combined trends.

- Start with [the repository map](README.md) and the [v1 domain contract](docs/domain.md).
- Use Domain-Driven Design and Hexagonal Architecture. Use the domain terms in the contract. Keep domain rules independent of Android, Compose, Room, HTTP, Axum, and SQLx. Put integrations behind application ports.
- Keep the Kotlin and Rust domain models aligned through shared terminology and the versioned API contract. Keep wire and database representations at their adapter boundaries.
- Check the working tree before editing and preserve existing user changes.
- Keep changes scoped to the request and follow the conventions of the code you touch.
- Run the checks relevant to your changes and report which checks ran and their results.

Add setup, build, and test commands to the README as each application is scaffolded.
