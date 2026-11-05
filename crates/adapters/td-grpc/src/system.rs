use td_application::DesktopUseCases;
use td_proto::v1::system_service_server::SystemService;
use td_proto::v1::{GetInfoRequest, GetInfoResponse};
use tonic::{Request, Response, Status};

pub struct SystemApi {
    app: DesktopUseCases,
}

impl SystemApi {
    pub fn new(app: DesktopUseCases) -> Self {
        Self { app }
    }
}

#[tonic::async_trait]
impl SystemService for SystemApi {
    async fn get_info(
        &self,
        _req: Request<GetInfoRequest>,
    ) -> Result<Response<GetInfoResponse>, Status> {
        let info = self.app.agent_info();
        Ok(Response::new(GetInfoResponse {
            version: info.version,
            platform: info.platform,
            documents_path: info.documents_path.display().to_string(),
            mode: "agent".into(),
        }))
    }
}
