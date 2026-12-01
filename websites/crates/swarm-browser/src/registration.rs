/// Install one complete event subscription set or roll back every attempted
/// registration. A throwing provider may attach a handler before throwing, so
/// rollback includes the failed attempt. Failed removals retain their handlers
/// for a cleanup retry instead of dropping callbacks still referenced by JS.
pub(crate) fn install_handlers<H>(
    handlers: Vec<H>,
    mut register: impl FnMut(&H) -> bool,
    mut remove: impl FnMut(&H) -> bool,
) -> Result<Vec<H>, Vec<H>> {
    let mut attempted = Vec::new();
    for handler in handlers {
        let success = register(&handler);
        attempted.push(handler);
        if !success {
            return Err(attempted.into_iter().filter(|h| !remove(h)).collect());
        }
    }
    Ok(attempted)
}
