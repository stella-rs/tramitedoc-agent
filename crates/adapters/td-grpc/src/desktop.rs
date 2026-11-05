use td_application::{DesktopUseCases, Folder};
use td_domain::DomainError;
use td_domain::model::FileContent;
use td_proto::v1::desktop_service_server::DesktopService;
use td_proto::v1::save_document_request::Source;
use td_proto::v1::*;
use tonic::{Request, Response, Status};

use crate::error::to_status;

pub struct DesktopApi {
    app: DesktopUseCases,
}

impl DesktopApi {
    pub fn new(app: DesktopUseCases) -> Self {
        Self { app }
    }
}

/// Empty subfolder = current year; "TEMP" = temporary folder (see `desktop.proto`).
fn folder(subfolder: &str) -> Folder {
    match subfolder {
        "" => Folder::Year(None),
        other => Folder::from_legacy(Some(other)),
    }
}

fn stored(file: Option<StoredFile>) -> Result<StoredFile, Status> {
    let f = file.ok_or_else(|| Status::invalid_argument("falta el archivo"))?;
    if f.filename.is_empty() {
        return Err(Status::invalid_argument("filename es requerido"));
    }
    Ok(f)
}

fn document(file: FileContent) -> Document {
    Document {
        filename: file.filename,
        content: file.bytes,
        path: file.path.display().to_string(),
    }
}

#[tonic::async_trait]
impl DesktopService for DesktopApi {
    async fn get_machine_info(
        &self,
        _: Request<GetMachineInfoRequest>,
    ) -> Result<Response<GetMachineInfoResponse>, Status> {
        let m = self.app.machine_info();
        Ok(Response::new(GetMachineInfoResponse {
            hostname: m.hostname,
            username: m.username,
            ip_address: m.ip_address,
            mac_address: m.mac_address,
            platform: m.platform,
            platform_release: m.platform_release,
            platform_version: m.platform_version,
            architecture: m.architecture,
            agent_version: m.agent_version,
            websocket_port: m.websocket_port.into(),
        }))
    }

    async fn list_sign_apps(
        &self,
        _: Request<ListSignAppsRequest>,
    ) -> Result<Response<ListSignAppsResponse>, Status> {
        let sign_apps = self
            .app
            .list_sign_apps()
            .into_iter()
            .map(|a| SignApp {
                id: a.id,
                name: a.name,
                path: a.path,
                version: a.version,
                is_default: a.is_default,
            })
            .collect();
        Ok(Response::new(ListSignAppsResponse { sign_apps }))
    }

    async fn save_document(
        &self,
        req: Request<SaveDocumentRequest>,
    ) -> Result<Response<SaveDocumentResponse>, Status> {
        let req = req.into_inner();
        let dest = stored(req.destination)?;
        let target = folder(&dest.subfolder);
        let saved = match req.source {
            Some(Source::Url(url)) => {
                self.app
                    .download(&url, &target, &dest.filename, req.open)
                    .await
            }
            Some(Source::Content(bytes)) => {
                self.app
                    .save(&bytes, &target, &dest.filename, req.open)
                    .await
            }
            None => Err(DomainError::invalid("se requiere url o content")),
        }
        .map_err(to_status)?;
        Ok(Response::new(SaveDocumentResponse {
            path: saved.path.display().to_string(),
            filename: saved.filename,
        }))
    }

    async fn read_document(
        &self,
        req: Request<ReadDocumentRequest>,
    ) -> Result<Response<ReadDocumentResponse>, Status> {
        let file = stored(req.into_inner().file)?;
        let content = self
            .app
            .read(&folder(&file.subfolder), &file.filename)
            .await
            .map_err(to_status)?;
        Ok(Response::new(ReadDocumentResponse {
            document: Some(document(content)),
        }))
    }

    async fn open_folder(
        &self,
        req: Request<OpenFolderRequest>,
    ) -> Result<Response<OpenFolderResponse>, Status> {
        let path = self
            .app
            .open_folder(&req.into_inner().subfolder)
            .await
            .map_err(to_status)?;
        Ok(Response::new(OpenFolderResponse {
            path: path.display().to_string(),
        }))
    }

    async fn convert_to_pdf(
        &self,
        req: Request<ConvertToPdfRequest>,
    ) -> Result<Response<ConvertToPdfResponse>, Status> {
        let file = stored(req.into_inner().file)?;
        let pdf = self
            .app
            .convert_to_pdf(&folder(&file.subfolder), &file.filename)
            .await
            .map_err(to_status)?;
        Ok(Response::new(ConvertToPdfResponse {
            document: Some(document(pdf.file)),
            used_existing_pdf: pdf.used_existing_pdf,
        }))
    }
}
