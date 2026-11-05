# tramitedoc-agent (Rust): desktop agent and server; CI publishes releases (release-rust.yml), these targets are for development and local installs.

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

.PHONY: help version check fmt lint test test-db test-sign test-real run api db db-down build build-api installer-windows \
	install-windows uninstall-windows install-macos uninstall-macos install-linux uninstall-linux \
	stop-windows cert-windows docker-api tag clean

help: ## Mostrar ayuda
	@echo "tramitedoc-agent v$(VERSION)"
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | sed 's/:.*## /\t/' | expand -t 22

version: ## Mostrar la versión del workspace
	@echo $(VERSION)

check: fmt lint test ## Formato, clippy y pruebas (lo mismo que la CI)

fmt: ## Verificar formato
	cargo fmt --all --check

lint: ## Clippy sin advertencias
	cargo clippy --workspace --all-targets --locked -- -D warnings

test: ## Pruebas (contratos WebSocket y REST incluidos)
	cargo test --workspace --locked

test-db: ## Pruebas de PostgreSQL (la base TD_TEST_DATABASE_URL se BORRA)
	@test -n "$(TD_TEST_DATABASE_URL)" || (echo "Definir TD_TEST_DATABASE_URL (base desechable)"; exit 1)
	cargo test -p td-postgres --locked

test-sign: ## Firma los 17 casos con la PKI de prueba y compara con testdata/test/out (resultado en target/test-sign; UPDATE=1 reescribe la referencia)
	TD_UPDATE_REFERENCE=$(UPDATE) cargo test -p tramitedoc-agent --test signing_report test_pki -- --ignored --nocapture

test-real: ## Firma todos los casos con los .pfx de testdata/real/certs (TD_REAL_PFX_PASSWORD; ver testdata/real/README.md)
	@test -n "$$TD_REAL_PFX_PASSWORD" || (echo "Falta TD_REAL_PFX_PASSWORD" && exit 1)
	cargo test -p tramitedoc-agent --test signing_report real_certificates -- --ignored --nocapture

run: ## Agente de escritorio (WebSocket 127.0.0.1:8765 + gRPC local)
	cargo run -p tramitedoc-agent

api: db ## Servidor REST + gRPC en :8000 (lee .env)
	cargo run -p tramitedoc-api -- serve

db: ## Levantar PostgreSQL de desarrollo (Docker)
	docker compose up -d tramitedoc-db

db-down: ## Detener PostgreSQL de desarrollo
	docker compose down

build: ## Compilar el agente (release) en dist/
	cargo build --release --locked -p tramitedoc-agent
	@$(MKDIR_DIST)
	$(COPY) target/release/$(BINARY) dist/$(BINARY)

build-api: ## Compilar el servidor (release)
	cargo build --release --locked -p tramitedoc-api

docker-api: ## Imagen Docker del servidor
	docker build -f docker/Dockerfile.api -t tramitedoc-api:$(VERSION) .

installer-windows: build ## Instalador de Windows en dist/release (Inno Setup; SIGN=1 firma con eSigner)
	@powershell -Command "if ('$(SIGN)') { & installers/windows/sign.ps1 -FilePath dist\tramitedoc-agent.exe }"
	@powershell -Command "(Get-Content installers/windows/installer.iss -Raw).Replace('PLACEHOLDER_VERSION', '$(VERSION)') | Set-Content installers/windows/installer.iss.tmp -NoNewline"
	"$(ISCC)" installers/windows/installer.iss.tmp
	@powershell -Command "Remove-Item installers/windows/installer.iss.tmp"
	@powershell -Command "if ('$(SIGN)') { & installers/windows/sign.ps1 -FilePath dist\release\tramitedoc-agent-setup-windows.exe } else { Write-Host 'Aviso: instalador SIN FIRMAR (SIGN=1 para firmar)' }"

stop-windows: ## Detener el agente en Windows
	@taskkill /f /im tramitedoc-agent.exe 2>nul || echo Agente no estaba corriendo.

install-windows: stop-windows build ## Instalar el build local en Windows (requiere Admin)
	@powershell -ExecutionPolicy Bypass -File installers/windows/install.ps1

uninstall-windows: stop-windows ## Desinstalar de Windows
	@powershell -ExecutionPolicy Bypass -File installers/windows/uninstall.ps1

cert-windows: ## Certificado autofirmado de firma de código (uso interno/GPO)
	@powershell -ExecutionPolicy Bypass -File installers/windows/generate-cert.ps1

install-macos: build ## Instalar el build local en macOS
	@bash installers/macos/install.sh

uninstall-macos: ## Desinstalar de macOS
	@bash installers/macos/uninstall.sh

install-linux: build ## Instalar el build local en Linux
	@bash installers/linux/install.sh

uninstall-linux: ## Desinstalar de Linux
	@bash installers/linux/uninstall.sh

tag: ## Crear y publicar el tag v<versión> (dispara el release)
	git tag v$(VERSION)
	git push origin v$(VERSION)

clean: ## Borrar compilados
	cargo clean
	rm -rf dist
