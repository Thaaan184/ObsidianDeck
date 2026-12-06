use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../frontend/dist"]
struct FrontendAssets;

pub async fn serve_spa(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');

    if raw_path.starts_with("api/") || raw_path == "api" {
        return (StatusCode::NOT_FOUND, "API route not found").into_response();
    }

    if !raw_path.is_empty()
        && let Some(file) = FrontendAssets::get(raw_path)
    {
        return asset_response(raw_path, file.data.into_owned());
    }

    // SPA fallback serves index.html only for non-asset client routes.
    if raw_path.contains('.') && !raw_path.ends_with(".html") {
        return (StatusCode::NOT_FOUND, "Asset not found").into_response();
    }

    match FrontendAssets::get("index.html") {
        Some(index) => {
            let mut res = asset_response("index.html", index.data.into_owned());
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-cache, no-store, must-revalidate"),
            );
            res
        }
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Frontend bundle is not built. Run npm run build in frontend/.",
        )
            .into_response(),
    }
}

fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache_control = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache_control.to_string()),
        ],
        bytes,
    )
        .into_response()
}
