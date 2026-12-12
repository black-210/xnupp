CC=clang
LD=ld
RUSTC=rustc
BUILD=build
RUST_BUILD=kernel/rust/target
CFLAGS=--target=i386-unknown-elf -m32 -ffreestanding -fno-pic -fno-stack-protector -fno-builtin -fno-strict-aliasing -Wall -Wextra -Iinclude
LDFLAGS=-m elf_i386 -T boot/linker.ld
RUSTFLAGS=--target i686-unknown-linux-gnu --crate-type staticlib -C panic=abort -C relocation-model=static -C opt-level=2

all: $(BUILD)/xnuxx.elf

$(BUILD):
	mkdir -p $(BUILD)

$(BUILD)/boot_entry.o: boot/boot_entry.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/boot_platform.o: boot/boot_platform.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/string.o: boot/string.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/kernel.o: kernel/kernel.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(RUST_BUILD)/libxnuxx_shell.a: kernel/rust/src/lib.rs | $(BUILD)
	mkdir -p $(RUST_BUILD)
	$(RUSTC) $(RUSTFLAGS) $< -o $@

$(BUILD)/bootloader.o: security/bootloader.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/crypto.o: security/crypto.c | $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/multiboot2.o: boot/multiboot2.S | $(BUILD)
	$(CC) --target=i386-unknown-elf -c $< -o $@

$(BUILD)/xnuxx.elf: $(BUILD)/multiboot2.o $(BUILD)/boot_entry.o $(BUILD)/boot_platform.o $(BUILD)/string.o $(BUILD)/kernel.o $(RUST_BUILD)/libxnuxx_shell.a $(BUILD)/bootloader.o $(BUILD)/crypto.o
	$(LD) $(LDFLAGS) -o $@ $^

clean:
	rm -rf $(BUILD)

.PHONY: all clean
