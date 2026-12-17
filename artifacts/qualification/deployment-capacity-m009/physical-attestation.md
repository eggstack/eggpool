# M009 Measurement Host Attestation

Evidence source: the machine-readable reports retained in this directory. Each
report carries the runner's own environment attestation (`environment`), which
records the kernel, OS, CPU count, memory, storage class, and virtualization
type read from procfs, sysfs, DMI and `systemd-detect-virt` at run time.

**This host is a virtual machine. It is not representative hardware.** The
figures in this directory are qualified accordingly and no public serving
envelope is published from them.

- Target: Linux aarch64 guest, direct-kernel boot of an Ubuntu 24.04.5 LTS
  cloud image under QEMU 11.1.4 with HVF acceleration on an Apple M4 Pro host.
- Virtualization: `qemu` (the runner's attestation records
  `virtualization_type: qemu`, `container_type: none`). The host is macOS
  arm64; the guest is not bare metal.
- Kernel: 6.8.0-147-generic. OS: Ubuntu 24.04.5 LTS.
- CPUs: 8 logical CPUs, one thread per core, vendor `Apple` (the guest CPU
  model is not exposed by the hypervisor).
- Memory: 16,734,015,488 bytes (about 15.6 GiB).
- Root storage: virtio block device, ext4, non-rotational.
- Qualification database: a dedicated QEMU NVMe namespace (`nvme0n1`, ext4,
  non-rotational); the runner's attestation records
  `qualification_database_storage: {device_class: nvme, filesystem: ext4,
  storage_medium_class: non-rotational}`.
- Process file-descriptor limit inside the guest: 65,535 (`ulimit -n 65535`),
  so the transport connection ceiling is never the client-side limit.
- Toolchain: rustc 1.100.0 and cargo 1.100.0 on the macOS arm64 build host;
  the binaries were cross-compiled with
  `cargo zigbuild --release --target aarch64-unknown-linux-gnu`.
- Binary identities: see `binaries.sha256`. Every binary is a distinct build,
  so a cell's result identifies the code it measured.
- Guest CPU steal was 0 in every recorded cell, and the cells of a pair were
  interleaved with alternating order so that host drift affected both arms.

## Comparison with the recorded reference host

`plans/closure/on-prem-concurrency-performance/002-status.md` records a
bare-metal i9-9900K host with 16 logical CPUs and an NVMe drive, and a
16-concurrency finite cell of 341.3 req/s. That figure did not reproduce on
this virtualised guest, whose own 16-concurrency finite cells are in the
800-900 req/s range. The two numbers are not comparable: they are different
workloads on different hardware, and only the paired within-grid
comparisons in this directory support a decision.
