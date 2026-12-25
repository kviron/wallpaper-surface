use std::sync::{Arc, Barrier};
use wallpaper_surface_sdk::{Completion, Error, Extent, Surface};

fn e(w: u32, h: u32) -> Extent {
    Extent::new(w, h).unwrap()
}

#[test]
fn dimensions_and_exact_pixel_length() {
    assert_eq!(Extent::new(0, 4), Err(Error::InvalidExtent));
    assert_eq!(Extent::new(u32::MAX, u32::MAX), Err(Error::InvalidExtent));
    let surface = Surface::new(e(2, 1));
    let g = surface.generation().unwrap();
    assert_eq!(surface.publish(&g, &[0; 7]), Err(Error::FrameLength));
    assert_eq!(surface.publish(&g, &[1; 8]).unwrap().sequence, 1);
    assert_eq!(surface.publish(&g, &[0; 9]), Err(Error::FrameLength));
    let f = surface.acquire().unwrap().unwrap();
    assert_eq!(f.pixels(), &[1; 8]);
}

#[test]
fn latest_slot_replaces_and_lease_backpressure() {
    let surface = Surface::new(e(1, 1));
    let g = surface.generation().unwrap();
    surface.publish(&g, &[1; 4]).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    for n in 2u8..=100 {
        surface.publish(&g, &[n; 4]).unwrap();
    }
    assert!(matches!(surface.acquire(), Err(Error::Busy)));
    assert_eq!(lease.pixels(), &[1; 4]);
    assert_eq!(lease.acknowledge().unwrap(), Completion::Presented);
    let latest = surface.acquire().unwrap().unwrap();
    assert_eq!(latest.id().sequence, 100);
    assert_eq!(latest.pixels(), &[100; 4]);
    drop(latest);
    assert!(surface.acquire().unwrap().is_none());
}

#[test]
fn resize_fences_and_preserves_old_lease_until_release() {
    let surface = Surface::new(e(1, 1));
    let old = surface.generation().unwrap();
    surface.publish(&old, &[1; 4]).unwrap();
    let lease = surface.acquire().unwrap().unwrap();
    surface.publish(&old, &[2; 4]).unwrap();
    let new = surface.resize(e(2, 2)).unwrap();
    assert_eq!(surface.publish(&old, &[3; 4]), Err(Error::StaleGeneration));
    assert_eq!(new.number(), old.number() + 1);
    assert!(!lease.is_current().unwrap());
    assert!(matches!(surface.acquire(), Err(Error::Busy)));
    let id = surface.publish(&new, &[4; 16]).unwrap();
    assert_eq!(lease.acknowledge().unwrap(), Completion::Stale);
    let f = surface.acquire().unwrap().unwrap();
    assert_eq!(id, f.id());
    assert_eq!(f.extent(), e(2, 2));
    assert_eq!(f.pixels(), &[4; 16]);
}

#[test]
fn close_is_terminal_and_idempotent() {
    let surface = Surface::new(e(1, 1));
    let g = surface.generation().unwrap();
    surface.publish(&g, &[1; 4]).unwrap();
    let f = surface.acquire().unwrap().unwrap();
    surface.publish(&g, &[2; 4]).unwrap();
    surface.close().unwrap();
    surface.close().unwrap();
    assert_eq!(surface.publish(&g, &[3; 4]), Err(Error::Closed));
    assert!(matches!(surface.acquire(), Err(Error::Closed)));
    assert!(matches!(surface.generation(), Err(Error::Closed)));
    assert!(matches!(surface.resize(e(2, 1)), Err(Error::Closed)));
    assert_eq!(f.acknowledge().unwrap(), Completion::Stale);
}

#[test]
fn permits_do_not_cross_surfaces_and_owner_drop_closes() {
    let a = Surface::new(e(1, 1));
    let b = Surface::new(e(1, 1));
    let g = a.generation().unwrap();
    assert_eq!(b.publish(&g, &[1; 4]), Err(Error::StaleGeneration));
    a.publish(&g, &[1; 4]).unwrap();
    let f = a.acquire().unwrap().unwrap();
    drop(a);
    assert_eq!(f.acknowledge().unwrap(), Completion::Stale);
}

#[test]
fn concurrent_publish_stays_bounded_across_resize_and_cancel() {
    let surface = Arc::new(Surface::new(e(1, 1)));
    let old = surface.generation().unwrap();
    surface.publish(&old, &[1; 4]).unwrap();
    let f = surface.acquire().unwrap().unwrap();
    let ready = Arc::new(Barrier::new(2));
    let gate = Arc::new(Barrier::new(2));
    let worker = {
        let surface = surface.clone();
        let ready = ready.clone();
        let gate = gate.clone();
        let old = old.clone();
        std::thread::spawn(move || {
            for _ in 0..100 {
                surface.publish(&old, &[2; 4]).unwrap();
            }
            ready.wait();
            gate.wait();
            assert_eq!(surface.publish(&old, &[3; 4]), Err(Error::StaleGeneration));
        })
    };
    ready.wait();
    let new = surface.resize(e(2, 1)).unwrap();
    let id = surface.publish(&new, &[4; 8]).unwrap();
    gate.wait();
    worker.join().unwrap();
    drop(f); // cancellation releases without acknowledgement
    let f = surface.acquire().unwrap().unwrap();
    assert_eq!(f.id(), id);
    assert_eq!(f.pixels(), &[4; 8]);
}
