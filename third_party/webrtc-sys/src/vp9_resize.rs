/*
 * Tether: how VP9's small sizes are made. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

//! libvpx makes the smallest size of a picture from the whole one with these, unless the sides of
//! the next bigger one can be divided by 8. Its own are thorough, slow, and use a single processor:
//! for 1920x1080 they took 10 of the 27 ms a picture needed. The ones here are linked in their
//! place, as only its VP9 encoder calls them.

use std::ffi::{c_int, c_uint};

/// libyuv's filter that takes all pixels into account.
const FILTER_BOX: c_uint = 3;

extern "C" {
    fn ScalePlane(
        from: *const u8,
        from_stride: c_int,
        from_width: c_int,
        from_height: c_int,
        to: *mut u8,
        to_stride: c_int,
        to_width: c_int,
        to_height: c_int,
        filter: c_uint,
    ) -> c_int;

    fn ScalePlane_16(
        from: *const u16,
        from_stride: c_int,
        from_width: c_int,
        from_height: c_int,
        to: *mut u16,
        to_stride: c_int,
        to_width: c_int,
        to_height: c_int,
        filter: c_uint,
    ) -> c_int;
}

#[no_mangle]
unsafe extern "C" fn vp9_resize_plane(
    from: *const u8,
    height: c_int,
    width: c_int,
    stride: c_int,
    to: *mut u8,
    to_height: c_int,
    to_width: c_int,
    to_stride: c_int,
) {
    ScalePlane(from, stride, width, height, to, to_stride, to_width, to_height, FILTER_BOX);
}

/// For pictures with more than 8 bits a colour. libvpx passes half of their address.
#[no_mangle]
unsafe extern "C" fn vp9_highbd_resize_plane(
    from: *const u8,
    height: c_int,
    width: c_int,
    stride: c_int,
    to: *mut u8,
    to_height: c_int,
    to_width: c_int,
    to_stride: c_int,
    _bits: c_int,
) {
    let from = ((from as usize) << 1) as *const u16;
    let to = ((to as usize) << 1) as *mut u16;
    ScalePlane_16(from, stride, width, height, to, to_stride, to_width, to_height, FILTER_BOX);
}
