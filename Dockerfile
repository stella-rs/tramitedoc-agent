FROM python:3.11-slim

WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
        gcc \
        libc6-dev \
    && rm -rf /var/lib/apt/lists/*

COPY --from=ghcr.io/astral-sh/uv:latest /uv /usr/local/bin/uv

# Copiar todo antes de sync para que el paquete local se instale correctamente
COPY pyproject.toml uv.lock* ./
COPY src/ src/
RUN uv sync --frozen --no-dev

COPY entrypoint.sh /app/entrypoint.sh
RUN chmod +x /app/entrypoint.sh

RUN useradd -m -u 1001 tramitedoc && chown -R tramitedoc:tramitedoc /app
COPY --chown=tramitedoc:tramitedoc configs/assets/ /home/tramitedoc/.config/tramitedoc/assets/
USER tramitedoc

EXPOSE 8000

ENTRYPOINT ["/app/entrypoint.sh"]
