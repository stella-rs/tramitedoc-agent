"""File operation handlers: download_and_open, open_base64_doc, read_file, download_to_temp.

Mirrors Go's handlers/download_and_open.go, open_base64_doc.go, read_file.go, download_to_temp.go.
"""
from __future__ import annotations

import asyncio
import os
from pathlib import Path

from ..config import Config
from ..filesystem import (
    download_file, read_file_base64, write_file_base64,
    ensure_year_folder, ensure_temp_folder,
    get_current_year, get_file_path,
)
from ..launcher.platform import open_file
from ..logger import get_logger

log = get_logger()


async def handle_download_and_open(cfg: Config, payload: dict) -> dict:
    url = payload.get("url", "")
    filename = payload.get("filename", "")
    if not url or not filename:
        raise ValueError("url y filename son requeridos")

    year = payload.get("year") or get_current_year()
    log.info(f"download_and_open: URL={url} Filename={filename} Year={year}")

    ensure_year_folder(cfg.documents_path, year)
    file_path = str(Path(cfg.documents_path) / year / filename)

    await asyncio.to_thread(download_file, url, file_path)
    open_file(file_path)

    log.info(f"Descargado y abierto correctamente: {file_path}")
    return {"path": file_path, "filename": filename}


async def handle_open_base64_doc(cfg: Config, payload: dict) -> dict:
    filename = payload.get("filename", "")
    data = payload.get("data", "")
    if not filename or not data:
        raise ValueError("filename y data (base64) son requeridos")

    year = payload.get("year") or get_current_year()
    log.info(f"open_base64_doc: Filename={filename} Year={year}")

    ensure_year_folder(cfg.documents_path, year)
    file_path = str(Path(cfg.documents_path) / year / filename)

    write_file_base64(file_path, data)
    open_file(file_path)

    log.info(f"Guardado y abierto correctamente: {file_path}")
    return {"path": file_path, "filename": filename, "message": "Documento guardado y abierto correctamente"}


async def handle_read_file(cfg: Config, payload: dict) -> dict:
    filename = payload.get("filename", "")
    if not filename:
        raise ValueError("filename es requerido")

    year = payload.get("year") or payload.get("subfolder") or get_current_year()
    log.info(f"read_file: Filename={filename} Year={year}")

    file_path = get_file_path(cfg.documents_path, year, filename)
    b64_data, size = read_file_base64(file_path)

    log.info(f"Archivo leído correctamente: {file_path} ({size} bytes)")
    return {"filename": filename, "data": b64_data, "size": size}


async def handle_download_to_temp(cfg: Config, payload: dict) -> dict:
    url = payload.get("url", "")
    filename = payload.get("filename", "")
    if not url or not filename:
        raise ValueError("url y filename son requeridos")

    log.info(f"download_to_temp: URL={url} Filename={filename}")

    temp_path = ensure_temp_folder(cfg.documents_path)
    file_path = str(Path(temp_path) / filename)

    await asyncio.to_thread(download_file, url, file_path)

    log.info(f"Descargado a TEMP correctamente: {file_path}")
    return {"path": file_path, "filename": filename}

def _convert_docx_to_pdf(docx_path: str, output_dir: str) -> str:
    import shutil
    import subprocess
    import sys
    import tempfile
    import os
    from pathlib import Path

    temp_dir = tempfile.gettempdir()
    temp_docx = Path(temp_dir) / f"conv_temp_{Path(docx_path).name}"
        
    try:
        shutil.copy2(docx_path, temp_docx)
        path_to_convert = str(temp_docx)
    except Exception as e:
        log.warning(f"No se pudo crear copia temporal (archivo bloqueado): {e}")
        path_to_convert = docx_path

    try:
        libreoffice_candidates = [
            "libreoffice", "soffice",
            r"C:\Program Files\LibreOffice\program\soffice.exe",
            r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
        ]
        for lo in libreoffice_candidates:
            if shutil.which(lo) or Path(lo).exists():
                result = subprocess.run(
                    [lo, "--headless", "--convert-to", "pdf", "--outdir", output_dir, path_to_convert],
                    capture_output=True,
                    timeout=30,
                )
                if result.returncode == 0:
                    pdf_name = Path(path_to_convert).stem + ".pdf"
                    return str(Path(output_dir) / pdf_name)

        if sys.platform == "win32":
            try:
                import comtypes.client
                word = comtypes.client.CreateObject("Word.Application")
                word.Visible = False

                doc = word.Documents.Open(str(Path(path_to_convert).resolve()), ReadOnly=True)
                pdf_path = str(Path(output_dir) / (Path(docx_path).stem + ".pdf"))
                doc.SaveAs(pdf_path, FileFormat=17) # 17 = wdFormatPDF
                doc.Close()
                word.Quit()
                return pdf_path
            except Exception as e:
                log.warning(f"Word COM falló: {e}")

    finally:
        # Limpiar el archivo temporal si se creó
        if temp_docx.exists() and str(temp_docx) == path_to_convert:
            try:
                os.remove(temp_docx)
            except:
                pass

    raise RuntimeError("No se pudo convertir el documento. Intenta cerrando el archivo si el problema persiste.")

async def handle_convert_to_pdf(cfg: Config, payload: dict) -> dict:
    filename = payload.get("filename", "")
    if not filename:
        raise ValueError("filename es requerido")

    year = payload.get("year") or payload.get("subfolder") or get_current_year()
    file_path = get_file_path(cfg.documents_path, year, filename)
    path_obj = Path(file_path)

    if not path_obj.exists():
        raise FileNotFoundError(f"El archivo no existe: {file_path}")

    pdf_path = path_obj.with_suffix(".pdf")
    output_dir = str(path_obj.parent)

    try:
        log.info(f"Intentando convertir docx a pdf: {filename}")

        result_pdf_path = _convert_docx_to_pdf(file_path, output_dir)
        pdf_final_path = Path(result_pdf_path)
    except Exception as e:
        log.warning(f"La conversión falló o no hay software instalado: {e}")
        
        if pdf_path.exists():
            log.info(f"Se encontró un PDF existente '{pdf_path.name}'. Usándolo como respaldo.")
            pdf_final_path = pdf_path
        else:
            raise RuntimeError(
                "No se encontró software de conversión (Word/LibreOffice) "
                f"ni un archivo PDF previo llamado '{pdf_path.name}'. "
                "Por favor, guarda el documento como PDF manualmente antes de cargar."
            )

    b64_data, size = read_file_base64(str(pdf_final_path))
    pdf_filename = pdf_final_path.name

    log.info(f"PDF listo para subir: {pdf_filename} ({size} bytes)")
    return {"filename": pdf_filename, "data": b64_data, "size": size}