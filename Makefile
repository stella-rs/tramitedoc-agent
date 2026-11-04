# Makefile para Tramitedoc Agent (Multi-plataforma)

# 1. Deteccion de OS y configuracion de comandos
ifeq ($(OS),Windows_NT)
	OS_TYPE := Windows
	VERSION := $(shell uv run python -c "import re; print(re.search(r'version:\s*\"?([\d\.]+)\"?', open('project.yml').read()).group(1))")
	BINARY_NAME := tramitedoc-agent.exe
	PYTHONPATH_SET := set PYTHONPATH=src &&
	RM := rmdir /s /q
	CLEAN_FILES := del /q /f
	MKDIR := if not exist dist mkdir dist
	MKDIR_RELEASE := if not exist dist\release mkdir dist\release
	GREEN  := 
	YELLOW := 
	NC     := 
	PRINT  := @echo
	ADD_DATA := configs/assets;assets
	PYI_FLAGS := --noconsole --icon=installers/windows/icon.ico
	ISCC := C:\Program Files (x86)\Inno Setup 6\ISCC.exe
	VERSION_FILE_SRC := installers\windows\version_info.txt
	VERSION_FILE_TMP := installers\windows\version_info.tmp
	PATCH_VERSION_FILE = powershell -Command "$$v = '$(VERSION)'; $$parts = @($$v -split '\.'); while ($$parts.Count -lt 4) { $$parts += '0' }; $$tuple = ($$parts[0..3] -join ', '); $$c = Get-Content '$(VERSION_FILE_SRC)' -Raw; $$c = $$c -replace 'PLACEHOLDER_VERSION_TUPLE', $$tuple; $$c = $$c -replace 'PLACEHOLDER_VERSION', $$v; Set-Content '$(VERSION_FILE_TMP)' -Value $$c -NoNewline"
	VERSION_FILE_ARG := --version-file=$(VERSION_FILE_TMP)
	CLEANUP_VERSION_FILE = @if exist $(VERSION_FILE_TMP) del $(VERSION_FILE_TMP)
else
	UNAME_S := $(shell uname -s)
	OS_TYPE := $(UNAME_S)
	VERSION := $(shell grep '^version:' project.yml | awk '{print $$2}' | tr -d '"')
	BINARY_NAME := tramitedoc-agent
	PYTHONPATH_SET := PYTHONPATH=src
	RM := rm -rf
	CLEAN_FILES := rm -f
	MKDIR := mkdir -p dist
	MKDIR_RELEASE := mkdir -p dist/release
	GREEN  := \033[0;32m
	YELLOW := \033[1;33m
	NC     := \033[0m
	PRINT  := @printf "$(GREEN)%s$(NC)\n"
	ADD_DATA := configs/assets:assets
	PYI_FLAGS :=
	ISCC := iscc
	PATCH_VERSION_FILE := @true
	VERSION_FILE_ARG :=
	CLEANUP_VERSION_FILE := @true
endif

.PHONY: help dev api db db-down db-migrate build build-win7 clean version run deps tag install-windows install-macos install-linux

help: ## Mostrar ayuda
	$(PRINT) "Tramitedoc Agent Python v$(VERSION) ($(OS_TYPE))"
	@echo "Comandos disponibles:"
	@echo "  dev                 Iniciar agente WebSocket (modo desarrollo)"
	@echo "  api                 Iniciar API REST HTTP (requiere .env con DATABASE_URL y ZITADEL_*)"
	@echo "  db                  Levantar solo PostgreSQL con Docker"
	@echo "  db-down             Detener PostgreSQL"
	@echo "  db-migrate          Aplicar migraciones pendientes"
	@echo "  build               Compilar ejecutable"
	@echo "  build-win7          Compilar para Windows 7 (Python 3.8, ejecutar en Windows)"
	@echo "  clean               Limpiar archivos temporales"
	@echo "  install-windows     Instalar en Windows (Requiere Admin)"
	@echo "  installer-windows   Crear instalador EXE en dist/release (SIGN=1 para firmar con eSigner)"
	@echo "  cert-windows        Generar certificado autofirmado para firmar el instalador"
	@echo "  stop-windows        Detener agente en Windows"

stop-windows: ## Detener agente en Windows
	@taskkill /f /im tramitedoc-agent.exe 2>nul || echo Agente no estaba corriendo.

cert-windows: ## Generar certificado autofirmado para firmar el instalador (uso interno/GPO)
	@powershell -ExecutionPolicy Bypass -File scripts/generate-windows-cert.ps1

version: ## Mostrar version
	@echo $(VERSION)

deps: ## Instalar dependencias con uv
	$(PRINT) "Installing dependencies..."
	uv sync

run: ## Ejecutar agente
	$(PRINT) "Running agent..."
	uv run tramitedoc-agent

dev: ## Iniciar agente WebSocket en modo desarrollo
	$(PRINT) "Starting WebSocket agent..."
	uv run tramitedoc-agent serve

api: ## Iniciar API REST HTTP (carga .env automáticamente)
	$(PRINT) "Starting API server..."
	uv run tramitedoc-agent api

db: ## Levantar PostgreSQL con Docker
	$(PRINT) "Starting database..."
	docker compose up -d tramitedoc-db

db-down: ## Detener PostgreSQL
	$(PRINT) "Stopping database..."
	docker compose down

db-migrate: ## Aplicar migraciones pendientes
	$(PRINT) "Running migrations..."
	@cat src/tramitedoc_agent/db/migrations/002_add_sub.sql | \
		docker exec -i tramitedoc-db psql -U tramitedoc -d tramitedoc

#
# Build con PyInstaller
#

build: ## Compilar para plataforma actual
	$(PRINT) "Building $(BINARY_NAME) for $(OS_TYPE)..."
	@$(MKDIR)
	$(PATCH_VERSION_FILE)
	$(PYTHONPATH_SET) uv run pyinstaller --noconfirm --clean --onefile $(PYI_FLAGS) $(VERSION_FILE_ARG) \
		--name "tramitedoc-agent" \
		--add-data "$(ADD_DATA)" \
		--collect-submodules tramitedoc_agent \
		src/tramitedoc_agent/main.py
	$(CLEANUP_VERSION_FILE)
	$(PRINT) "✓ dist/$(BINARY_NAME)"

build-win7: ## Compilar para Windows 7 (Python 3.8, ejecutar en Windows)
	$(PRINT) "Building $(BINARY_NAME) for Windows 7 (Python 3.8)..."
	@$(MKDIR)
	uv --project win7 run --python 3.8 pyinstaller --noconfirm --clean --onefile $(PYI_FLAGS) \
		--name "tramitedoc-agent" \
		--add-data "$(ADD_DATA)" \
		--collect-submodules tramitedoc_agent \
		--paths src \
		src/tramitedoc_agent/main.py
	$(PRINT) "✓ dist/$(BINARY_NAME) (Windows 7 compatible)"

clean: ## Limpiar archivos de build
	$(PRINT) "Cleaning build artifacts..."
ifeq ($(OS),Windows_NT)
	@if exist build $(RM) build
	@if exist dist $(RM) dist
	@if exist *.spec $(CLEAN_FILES) *.spec
	@if exist installers\windows\installer.iss.tmp del installers\windows\installer.iss.tmp
else
	@$(RM) build dist *.spec
endif
	$(PRINT) "Clean complete!"

#
# Instalacion / Desinstalacion
#

install-windows: stop-windows build ## Instalar en Windows
	@powershell -ExecutionPolicy Bypass -File scripts/install-windows.ps1

uninstall-windows: stop-windows ## Desinstalar de Windows
	@powershell -ExecutionPolicy Bypass -File scripts/uninstall-windows.ps1

installer-windows: build ## Crear instalador .exe (Inno Setup)
	@if defined SIGN ( \
		$(PRINT) "Firmando agente (dist\tramitedoc-agent.exe) con eSigner..." && \
		powershell -ExecutionPolicy Bypass -File scripts/sign-windows-installer.ps1 -FilePath "dist\tramitedoc-agent.exe" \
	)
	@$(MKDIR_RELEASE)
	$(PRINT) "Parchando installer.iss con version $(VERSION)..."
	@powershell -Command "$$content = Get-Content 'installers/windows/installer.iss' -Raw; $$content = $$content -replace 'PLACEHOLDER_VERSION', '$(VERSION)'; Set-Content 'installers/windows/installer.iss.tmp' -Value $$content -NoNewline"
	@if exist "$(ISCC)" ( \
		"$(ISCC)" installers/windows/installer.iss.tmp && \
		del installers\windows\installer.iss.tmp \
	) else ( \
		where iscc >nul 2>nul && ( \
			iscc installers/windows/installer.iss.tmp && \
			del installers\windows\installer.iss.tmp \
		) || ( \
			echo ERROR: No se encontro ISCC.exe en "$(ISCC)" ni en el PATH. && \
			echo Instala Inno Setup 6: https://jrsoftware.org/isdl.php && \
			del installers\windows\installer.iss.tmp && \
			exit 1 \
		) \
	)
	$(PRINT) "✓ Instalador creado en dist/release/"
	@if defined SIGN ( \
		$(PRINT) "Firmando instalador con eSigner..." && \
		powershell -ExecutionPolicy Bypass -File scripts/sign-windows-installer.ps1 -FilePath "dist\release\tramitedoc-agent-setup-windows.exe" \
	) else ( \
		echo Aviso: SIGN no definido, instalador SIN FIRMAR. && \
		echo Define SIGN=1 para firmar con el certificado eSigner ^(configurado via eSignerCKA^). \
	)

install-macos: build ## Instalar en macOS
	@bash scripts/install-macos.sh

uninstall-macos: ## Desinstalar de macOS
	@bash scripts/uninstall-macos.sh

install-linux: build ## Instalar en Linux
	@bash scripts/install-linux.sh

uninstall-linux: ## Desinstalar de Linux
	@bash scripts/uninstall-linux.sh

tag: ## Crear y pushear tag
	git tag v$(VERSION)
	git push origin v$(VERSION)

# ============================================
# Multi-Platform Builds
# ============================================

build-all-platforms: ## Compilar para todas las plataformas
ifeq ($(OS),Windows_NT)
	@powershell -ExecutionPolicy Bypass -File scripts/build-all-platforms.ps1 $(VERSION)
else
	@bash scripts/build-all-platforms.sh $(VERSION)
endif

docker-setup: ## Configurar Docker para multi-arquitectura
	@docker buildx create --use --name multiarch-builder 2>/dev/null || true
	@docker buildx inspect --bootstrap
	$(PRINT) "✓ Docker buildx configurado"

build-docker: ## Compilar con Docker Compose (Linux AMD64 + ARM64)
ifeq ($(OS),Windows_NT)
	@powershell -ExecutionPolicy Bypass -File scripts/build-docker.ps1 $(VERSION)
else
	@bash scripts/build-docker.sh $(VERSION)
endif

docker-logs: ## Ver logs de Docker Compose
	docker compose logs

docker-clean-all: ## Limpiar todo (contenedores, imágenes, volúmenes)
	$(PRINT) "Cleaning all Docker resources..."
	docker compose down -v --remove-orphans
	docker system prune -af --volumes
	$(PRINT) "Docker cleanup complete!"
