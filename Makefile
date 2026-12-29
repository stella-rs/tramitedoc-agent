# tramitedoc-agent (Rust): development targets and local installs; CI publishes releases (release-rust.yml).

# Platform commands, workspace version and phony targets
ifeq ($(OS),Windows_NT)
	BINARY := tramitedoc-agent.exe
	COPY := copy /Y
	MKDIR_DIST := if not exist dist mkdir dist
	ISCC := C:\Program Files (x86)\Inno Setup 6\ISCC.exe
else
	BINARY := tramitedoc-agent
	COPY := cp
	MKDIR_DIST := mkdir -p dist
	ISCC := iscc
endif
VERSION := $(shell cargo metadata --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"name":"tramitedoc-agent","version":"\([^"]*\)".*/\1/p')
.PHONY: help version run build check fmt lint test test-dnie test-keychain test-perf test-sign test-real \
	installer/windows install/windows uninstall/windows stop/windows cert/windows \
	install/macos uninstall/macos install/linux uninstall/linux tag clean

# Info
help:
	@awk '/^# /{h=substr($$0,3);next} /^[a-zA-Z_\/-]+:/{if(h!=""){printf "%s%s\n",(n++?"\n":""),h;h=""} sub(/:.*/,"");print "  "$$0}' $(MAKEFILE_LIST)

version:
	@echo $(VERSION)

# Run and build
run:
	set -a; [ -f .env ] && . ./.env; set +a; cargo run -p tramitedoc-agent

build:
	cargo build --release --locked -p tramitedoc-agent
	@$(MKDIR_DIST)
	$(COPY) target/release/$(BINARY) dist/$(BINARY)

# Quality (same as CI)
check: fmt lint test

fmt:
	cargo fmt --all --check

lint:
	cargo clippy --workspace --all-targets --locked -- -D warnings

# Tests (material in test/): `make test`, one crate with PKG=td-dnie, filter by name with T=origin
test:
	cargo test --locked $(if $(PKG),-p $(PKG),--workspace) $(if $(T),-- $(T))

test-dnie:
	cargo test --locked -p td-dnie

# macOS: imports the test PKI into a temporary keychain (as the CI does)
test-keychain:
	TD_KEYCHAIN_TEST=1 cargo test --locked -p td-certstore-macos --test real_keychain

# Signing and validation times, with a maximum each (release build; also in CI)
test-perf:
	cargo test --release --locked -p tramitedoc-agent --test perf -- --ignored --nocapture

# Signing reports
test-sign:
	TD_UPDATE_REFERENCE=$(UPDATE) cargo test -p tramitedoc-agent --test signing_report test_pki -- --ignored --nocapture

test-real:
	@test -n "$$TD_REAL_PFX_PASSWORD" || (echo "Falta TD_REAL_PFX_PASSWORD" && exit 1)
	cargo test -p tramitedoc-agent --test signing_report real_certificates -- --ignored --nocapture

# Windows
installer/windows: build
	@powershell -Command "if ('$(SIGN)') { & installers/windows/sign.ps1 -FilePath dist\tramitedoc-agent.exe }"
	@powershell -Command "(Get-Content installers/windows/installer.iss -Raw).Replace('PLACEHOLDER_VERSION', '$(VERSION)') | Set-Content installers/windows/installer.iss.tmp -NoNewline"
	"$(ISCC)" installers/windows/installer.iss.tmp
	@powershell -Command "Remove-Item installers/windows/installer.iss.tmp"
	@powershell -Command "if ('$(SIGN)') { & installers/windows/sign.ps1 -FilePath dist\release\tramitedoc-agent-setup-windows.exe } else { Write-Host 'Aviso: instalador SIN FIRMAR (SIGN=1 para firmar)' }"

install/windows: stop/windows build
	@powershell -ExecutionPolicy Bypass -File installers/windows/install.ps1

uninstall/windows: stop/windows
	@powershell -ExecutionPolicy Bypass -File installers/windows/uninstall.ps1

stop/windows:
	@taskkill /f /im tramitedoc-agent.exe 2>nul || echo Agente no estaba corriendo.

cert/windows:
	@powershell -ExecutionPolicy Bypass -File installers/windows/generate-cert.ps1

# macOS
install/macos: build
	@bash installers/macos/install.sh

uninstall/macos:
	@bash installers/macos/uninstall.sh

# Linux
install/linux: build
	@bash installers/linux/install.sh

uninstall/linux:
	@bash installers/linux/uninstall.sh

# Release and cleanup
tag:
	git tag v$(VERSION)
	git push origin v$(VERSION)

clean:
	cargo clean
	rm -rf dist
