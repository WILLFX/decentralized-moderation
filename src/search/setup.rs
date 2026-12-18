//! The Reader uses the authenticated official index supplied with the application.
use super::*;
pub(super) fn official(app: &Shared) -> Result<()> {
    let mut access = crate::browser::official::current()?;
    // This Reader resolves approval provenance through the persistent index.
    if access.deployment.persistent.is_none() {
        return Err("INVALID_VERSION_PROFILE");
    }
    access.timing.clock_error_seconds = 0;
    access.display = None;
    app.borrow_mut().profile = Some(SearchProfile {
        content_gateway: access.gateway_url.clone(),
        access,
        page_size: 6,
    });
    Ok(())
}
