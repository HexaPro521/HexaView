//! Work beside the interface: threads or, on the web, between two frames.
#[cfg(not(target_arch = "wasm32"))]
mod system {
    use std::sync::mpsc;
    pub use std::thread::scope;
    pub fn spawn(f: impl FnOnce() + Send + 'static) { std::thread::spawn(f); }
    pub type Queue<J> = mpsc::Sender<J>;
    /// Runs `f` for each job sent, newest first: that is what is on screen now. Ends with the queue.
    pub fn worker<J: Send + 'static>(mut f: impl FnMut(J) + Send + 'static) -> Queue<J> {
        let (ask, jobs) = mpsc::channel::<J>();
        spawn(move || while let Ok(first) = jobs.recv() {
            let mut all = vec![first];
            all.extend(jobs.try_iter());
            while let Some(j) = all.pop() { f(j); all.extend(jobs.try_iter()) }
        });
        ask
    }
}
#[cfg(target_arch = "wasm32")]
mod system {
    use std::{cell::{Cell, RefCell}, rc::Rc};
    use wasm_bindgen_futures::spawn_local;
    pub struct Scope;
    impl Scope { pub fn spawn(&self, f: impl FnOnce()) { f() } }
    pub fn scope(f: impl FnOnce(&Scope)) { f(&Scope) }
    pub fn spawn(f: impl FnOnce() + 'static) { spawn_local(async move { crate::web::pause().await; f() }) }

    struct Shared<J> { jobs: RefCell<Vec<J>>, busy: Cell<bool>, run: Box<dyn Fn(J) -> std::pin::Pin<Box<dyn Future<Output = ()>>>> }
    pub struct Queue<J>(Rc<Shared<J>>);
    /// Runs `f` for each job sent, newest first, and lets the page breathe in between.
    pub fn worker<J: 'static, R: Future<Output = ()> + 'static>(f: impl Fn(J) -> R + 'static) -> Queue<J> {
        Queue(Rc::new(Shared { jobs: Default::default(), busy: Cell::new(false), run: Box::new(move |j| Box::pin(f(j))) }))
    }
    impl<J: 'static> Queue<J> {
        pub fn send(&self, j: J) -> Result<(), ()> {
            self.0.jobs.borrow_mut().push(j);
            if self.0.busy.replace(true) { return Ok(()) }
            let weak = Rc::downgrade(&self.0);
            spawn_local(async move { loop {
                crate::web::pause().await;
                let Some(s) = weak.upgrade() else { return };
                let Some(j) = s.jobs.borrow_mut().pop() else { s.busy.set(false); return };
                let work = (s.run)(j);
                drop(s);
                work.await;
            } });
            Ok(())
        }
    }
}
pub use system::*;
