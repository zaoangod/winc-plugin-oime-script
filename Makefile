WINC ?= $(if $(wildcard /Applications/winc.app/Contents/MacOS/winc),/Applications/winc.app/Contents/MacOS/winc,winc)
PYTHON ?= python3
CARGO_TARGET_DIR ?= target
export CARGO_TARGET_DIR
PLUGIN := plugins/oime-script
PROGRAM := $(PLUGIN)/.winc-bin/oime-script
PACKAGE := "$(PYTHON)" scripts/package.py

.PHONY: build test check pack install native offline universal

build:
	cargo build --locked --release
	mkdir -p "$(dir $(PROGRAM))"
	cp "$(CARGO_TARGET_DIR)/release/oime-script" "$(PROGRAM).new"
	mv -f "$(PROGRAM).new" "$(PROGRAM)"

test: build
	cargo fmt --all -- --check
	cargo clippy --locked --offline --all-targets -- -D warnings
	cargo test --locked --offline
	$(PACKAGE) check
	"$(PYTHON)" -B -m unittest discover -s tests -p 'test_*.py'

check: test
	"$(WINC)" plugin check "$(PLUGIN)"

# 本地用 Winc 校验并打包。CI 使用同一套文件列表和解包测试。
pack: check
	$(PACKAGE) native
	$(PACKAGE) universal --winc "$(WINC)"
	$(PACKAGE) offline --winc "$(WINC)"

install: check
	$(PACKAGE) install --winc "$(WINC)"

native offline universal: test
	$(PACKAGE) $@
