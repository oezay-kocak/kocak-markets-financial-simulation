//! Share the same history projection with the native analysis command.
use crate::runtime::ApplicationSession;
use kocak_engine::global_view;
impl ApplicationSession {
    pub fn global_detail(
        &mut self,
        id: &str,
        key: &str,
        range: usize,
    ) -> Result<global_view::GlobalDetail, String> {
        self.prepare_global(id, key, range)?.execute()
    }
}
