//! Memory of the graphics card that GTK is done with is kept for a moment, as
//! the next picture needs just as much again.
//!
//! On Linux GTK draws with Vulkan. For every picture of a video it asks the
//! driver for memory twice, and gives it back a moment later. NVIDIA's driver
//! takes milliseconds for each, on the thread that everything else of the app
//! waits for: that was most of what a video cost here, and things around it
//! moved less smoothly.
//!
//! GTK has no setting for it. But when it calls Vulkan, functions of the
//! program itself come before those of a library (build.rs makes them known),
//! so it calls the ones below. Should it take another way one day, then only
//! the time is lost again.

use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_int, c_void},
    mem, ptr,
    sync::{
        LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gtk::glib;

/// For how long. When little happens on a shared screen, its pictures come
/// further apart than a camera's.
const PATIENCE: Duration = Duration::from_secs(2);

/// How much of it at most: enough for a video as large as a 4K screen.
const MOST: u64 = 256 << 20;

/// What one piece must have in common with another to do in its place.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    device: usize,
    size: u64,
    kind: u32,
}

/// A piece that nobody uses.
struct Spare {
    shape: Shape,
    memory: u64,
    since: Instant,
}

#[derive(Default)]
struct Keeper {
    /// What's in use, by its device and its name there.
    lent: HashMap<(usize, u64), Shape>,
    /// The one that has waited longest first.
    spare: Vec<Spare>,
}

impl Keeper {
    /// A piece like that, if there is one.
    fn lend(&mut self, shape: Shape) -> Option<u64> {
        let at = self.spare.iter().rposition(|spare| spare.shape == shape)?;
        let memory = self.spare.remove(at).memory;
        self.lent.insert((shape.device, memory), shape);
        Some(memory)
    }

    /// A new one from the driver.
    fn got(&mut self, shape: Shape, memory: u64) {
        self.lent.insert((shape.device, memory), shape);
    }

    /// Keep this one, and say which ones are now too many. `None` if it isn't
    /// from here.
    fn take_back(&mut self, device: usize, memory: u64, now: Instant) -> Option<Vec<Spare>> {
        let shape = self.lent.remove(&(device, memory))?;
        self.spare.push(Spare { shape, memory, since: now });
        let mut much: u64 = self.spare.iter().map(|spare| spare.shape.size).sum();
        let mut too_many = 0;
        while much > MOST {
            much -= self.spare[too_many].shape.size;
            too_many += 1;
        }
        Some(self.spare.drain(..too_many).collect())
    }

    /// One that nobody has asked for in a while.
    fn unwanted(&mut self, now: Instant) -> Option<Spare> {
        let first = self.spare.first()?;
        (now.duration_since(first.since) >= PATIENCE).then(|| self.spare.remove(0))
    }

    fn all_of(&mut self, device: usize) -> Vec<Spare> {
        self.spare.extract_if(.., |spare| spare.shape.device == device).collect()
    }
}

fn keeper() -> MutexGuard<'static, Keeper> {
    static KEEPER: LazyLock<Mutex<Keeper>> = LazyLock::new(Mutex::default);
    KEEPER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Vulkan's `VkMemoryAllocateInfo`.
#[repr(C)]
struct Wish {
    structure: c_int,
    more: *const c_void,
    size: u64,
    kind: u32,
}

const SUCCESS: c_int = 0;
const OUT_OF_HOST_MEMORY: c_int = -1;
const OUT_OF_DEVICE_MEMORY: c_int = -2;

type Allocate = unsafe extern "C" fn(*mut c_void, *const Wish, *const c_void, *mut u64) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void, u64, *const c_void);
type Destroy = unsafe extern "C" fn(*mut c_void, *const c_void);

/// The library's own functions.
struct Library {
    allocate: Allocate,
    free: Free,
    destroy: Destroy,
}

static LIBRARY: LazyLock<Library> = LazyLock::new(|| {
    unsafe extern "C" {
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    // Of all libraries that come after the program itself.
    let next = ptr::without_provenance_mut(usize::MAX);
    let find = |name: &CStr| {
        // SAFETY: `RTLD_NEXT` and a name are all it needs.
        let found = unsafe { dlsym(next, name.as_ptr()) };
        assert!(!found.is_null(), "whoever calls {name:?} has Vulkan's library");
        found
    };
    // SAFETY: those are the types Vulkan gives them.
    unsafe {
        Library {
            allocate: mem::transmute::<*mut c_void, Allocate>(find(c"vkAllocateMemory")),
            free: mem::transmute::<*mut c_void, Free>(find(c"vkFreeMemory")),
            destroy: mem::transmute::<*mut c_void, Destroy>(find(c"vkDestroyDevice")),
        }
    }
});

fn release(pieces: impl IntoIterator<Item = Spare>) {
    for piece in pieces {
        let device = ptr::with_exposed_provenance_mut(piece.shape.device);
        // SAFETY: whoever used it has given it back, and nobody else gets it.
        unsafe { (LIBRARY.free)(device, piece.memory, ptr::null()) };
    }
}

/// Give back what's no longer wanted, a piece at a time, as each takes the
/// driver a while.
fn clear_up_later() {
    static UNDER_WAY: AtomicBool = AtomicBool::new(false);
    if UNDER_WAY.swap(true, Ordering::AcqRel) {
        return;
    }
    glib::timeout_add(Duration::from_millis(250), || {
        let mut keeper = keeper();
        let unwanted = keeper.unwanted(Instant::now());
        let done = unwanted.is_none() && keeper.spare.is_empty();
        if done {
            UNDER_WAY.store(false, Ordering::Release);
        }
        drop(keeper);
        release(unwanted);
        if done { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vkAllocateMemory(
    device: *mut c_void,
    wish: *const Wish,
    callbacks: *const c_void,
    memory: *mut u64,
) -> c_int {
    // SAFETY: the caller hands over what Vulkan asks for, here and below.
    let Wish { more, size, kind, .. } = unsafe { wish.read() };
    // Not what's shared with other programs, or made for one thing only.
    let plain = more.is_null() && callbacks.is_null();
    let shape = Shape { device: device.expose_provenance(), size, kind };
    if plain && let Some(spare) = keeper().lend(shape) {
        unsafe { memory.write(spare) };
        return SUCCESS;
    }
    let ask = || unsafe { (LIBRARY.allocate)(device, wish, callbacks, memory) };
    let mut answer = ask();
    if matches!(answer, OUT_OF_HOST_MEMORY | OUT_OF_DEVICE_MEMORY) {
        // There may be enough without what's kept here.
        let spare = keeper().all_of(shape.device);
        release(spare);
        answer = ask();
    }
    if plain && answer == SUCCESS {
        keeper().got(shape, unsafe { memory.read() });
    }
    answer
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vkFreeMemory(device: *mut c_void, memory: u64, callbacks: *const c_void) {
    let taken = keeper().take_back(device.expose_provenance(), memory, Instant::now());
    match taken {
        Some(too_many) => {
            release(too_many);
            clear_up_later();
        }
        // SAFETY: as the caller asked.
        None => unsafe { (LIBRARY.free)(device, memory, callbacks) },
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vkDestroyDevice(device: *mut c_void, callbacks: *const c_void) {
    let spare = keeper().all_of(device.expose_provenance());
    release(spare);
    // SAFETY: as the caller asked.
    unsafe { (LIBRARY.destroy)(device, callbacks) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Shape = Shape { device: 1, size: 4 << 20, kind: 7 };

    fn names(spare: impl IntoIterator<Item = Spare>) -> Vec<u64> {
        spare.into_iter().map(|spare| spare.memory).collect()
    }

    #[test]
    fn what_comes_back_is_lent_again() {
        let mut keeper = Keeper::default();
        let now = Instant::now();
        assert_eq!(keeper.lend(PICTURE), None);
        keeper.got(PICTURE, 10);
        // It's in use.
        assert_eq!(keeper.lend(PICTURE), None);
        assert_eq!(keeper.take_back(1, 10, now).map(names), Some(vec![]));
        for other in [
            Shape { device: 2, ..PICTURE },
            Shape { size: 5 << 20, ..PICTURE },
            Shape { size: 3 << 20, ..PICTURE },
            Shape { kind: 8, ..PICTURE },
        ] {
            assert_eq!(keeper.lend(other), None);
        }
        assert_eq!(keeper.lend(PICTURE), Some(10));
        assert_eq!(keeper.lend(PICTURE), None);
        // And once more.
        assert_eq!(keeper.take_back(1, 10, now).map(names), Some(vec![]));
        assert_eq!(keeper.lend(PICTURE), Some(10));
    }

    #[test]
    fn what_isnt_from_here_isnt_kept() {
        let mut keeper = Keeper::default();
        let now = Instant::now();
        keeper.got(PICTURE, 10);
        assert!(keeper.take_back(1, 11, now).is_none());
        assert!(keeper.take_back(2, 10, now).is_none());
        assert!(keeper.take_back(1, 10, now).is_some());
        // Nor twice.
        assert!(keeper.take_back(1, 10, now).is_none());
        assert_eq!(keeper.spare.len(), 1);
    }

    #[test]
    fn it_goes_once_nobody_wants_it() {
        let mut keeper = Keeper::default();
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        for memory in 1..=3 {
            keeper.got(PICTURE, memory);
        }
        for memory in 1..=3 {
            keeper.take_back(1, memory, at(memory * 100));
        }
        assert!(keeper.unwanted(at(2000)).is_none());
        assert_eq!(names(keeper.unwanted(at(2150))), [1]);
        assert!(keeper.unwanted(at(2150)).is_none());
        // The last one that came is lent first, and waits anew afterwards.
        assert_eq!(keeper.lend(PICTURE), Some(3));
        keeper.take_back(1, 3, at(2160));
        assert_eq!(names(keeper.unwanted(at(2400))), [2]);
        assert!(keeper.unwanted(at(4100)).is_none());
        assert_eq!(names(keeper.unwanted(at(4160))), [3]);
        assert!(keeper.spare.is_empty() && keeper.lent.is_empty());
    }

    #[test]
    fn there_is_a_limit() {
        let mut keeper = Keeper::default();
        let now = Instant::now();
        let large = Shape { size: MOST / 4, ..PICTURE };
        for memory in 1..=6 {
            keeper.got(large, memory);
        }
        for memory in 1..=4 {
            assert_eq!(keeper.take_back(1, memory, now).map(names), Some(vec![]));
        }
        assert_eq!(keeper.take_back(1, 5, now).map(names), Some(vec![1]));
        // More than there's room for at all.
        keeper.got(Shape { size: MOST + 1, ..PICTURE }, 7);
        assert_eq!(keeper.take_back(1, 7, now).map(names), Some(vec![2, 3, 4, 5, 7]));
        assert!(keeper.spare.is_empty());
    }

    #[test]
    fn a_device_takes_its_own_along() {
        let mut keeper = Keeper::default();
        let now = Instant::now();
        let other = Shape { device: 2, ..PICTURE };
        for (shape, memory) in [(PICTURE, 1), (other, 1), (PICTURE, 2)] {
            keeper.got(shape, memory);
            keeper.take_back(shape.device, memory, now);
        }
        assert_eq!(names(keeper.all_of(1)), [1, 2]);
        assert_eq!(keeper.lend(other), Some(1));
    }
}
