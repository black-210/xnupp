# xnu++ Kernel Layer

xnu++ uses a provider architecture.

Primary provider:

- XNU
- Mach
- BSD
- IOKit

Independent bring-up provider:

- native xnu++ kernel layer

The native provider is not a replacement for XNU.
It exists for independent kernel bring-up and development.

Orange OS is a userspace/distribution project built above xnu++.

The i386 native provider's interactive shell is implemented in freestanding
Rust under `kernel/rust`. It uses a fixed-size input buffer and does not
allocate memory. With Clang and the `i686-unknown-linux-gnu` Rust target
installed, build it with `make -f xnuxx.mk`; run its parser tests with
`cargo test --manifest-path kernel/rust/Cargo.toml`.

The `v0.2.0` shell adds command history (`history`, Up/Down), unambiguous Tab
completion, and a `version` command.

The Rust provider also includes a bounded device registry with resource-range
validation and explicit attach/suspend/resume/failure states. The shell can
report registry state and build-time capabilities, and `devices demo` walks a
simulated virtio lifecycle without touching hardware. A fixed-size diagnostic
ring is available through `logs`; old entries are counted when the ring wraps.
This is a host-tested model, not hardware discovery or a production-ready
kernel. XNU and other native boot components still contain C/C++ code, so the
repository is not yet Rust-only or ready to call stable.
