.PHONY: all build test run clean

all: build

build:
	cargo build --release

test:
	cargo test --all-targets

run:
	cargo run -- example.md

clean:
	cargo clean
