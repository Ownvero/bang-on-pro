//! VideoToolbox (macOS) hardware H.264 / HEVC decoding.
//!
//! The only module of the workspace with `unsafe` code besides the other FFI modules of this crate
//! (docs/adr/0001-platform-ffi.md). Rules: every `unsafe` block has a `// SAFETY:` comment; no
//! panic may unwind into VideoToolbox (the output callback runs under `catch_unwind`); every
//! failure is a `Result` the caller ([`crate::hybrid::HybridDecoder`]) answers by switching to the
//! software decoder.
//!
//! A session is created from the parameter sets of the sample entry (`avcC` / `hvcC`) with
//! hardware decoding required, so streams the hardware cannot take are declined up front. Samples
//! are fed as `CMSampleBuffer`s with asynchronous decompression (a couple in flight); the output
//! callback (on a VideoToolbox thread) copies each decoded
//! `CVPixelBuffer` (NV12 / P010-style biplanar) into planar [`PixelData::Yuv8`] /
//! [`PixelData::Yuv16`]. VideoToolbox emits pictures in decoding order, so a reorder buffer of the
//! stream's own depth (`max_num_reorder_frames` / `sps_max_num_reorder_pics`) puts them in
//! presentation order, as the software decoders do.

use std::ffi::c_void;
use std::panic::AssertUnwindSafe;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use filmcraft_codecs::hw::{NalCodec, NalStreamInfo};
use filmcraft_codecs::{CodecError, DecodedFrame, Result, VideoDecoder};
use filmcraft_frame::{Chroma, PixelData, VideoFrame, pool};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimeFlags, CMVideoFormatDescriptionCreate,
    CMVideoFormatDescriptionCreateFromH264ParameterSets, CMVideoFormatDescriptionCreateFromHEVCParameterSets, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_core_video::{
    CVImageBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth,
    CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey,
};
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord, VTDecompressionSession,
    kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder, kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder,
};

/// `CVPixelBuffer` formats we ask VideoToolbox for: biplanar Y + interleaved CbCr, 8-bit or
/// 10-bit in the high bits of 16-bit words.
const NV12_VIDEO: u32 = u32::from_be_bytes(*b"420v");
const NV12_FULL: u32 = u32::from_be_bytes(*b"420f");
const P010_VIDEO: u32 = u32::from_be_bytes(*b"x420");
const P010_FULL: u32 = u32::from_be_bytes(*b"xf20");
const NV16_VIDEO: u32 = u32::from_be_bytes(*b"422v");
const NV16_FULL: u32 = u32::from_be_bytes(*b"422f");
const P210_VIDEO: u32 = u32::from_be_bytes(*b"x422");
const P210_FULL: u32 = u32::from_be_bytes(*b"xf22");
/// Packed 16-bit 4:4:4:4 AY'CbCr (`kCVPixelFormatType_4444AYpCbCr16`), used for ProRes 4444 / XQ.
const Y416: u32 = u32::from_be_bytes(*b"y416");
/// H.264 and HEVC parameter parsing both enforce a maximum decoded-picture
/// buffer and reorder depth of 16 pictures.
const MAX_REORDER_DEPTH: usize = 16;

fn validate_reorder_depth(reorder: usize) -> std::result::Result<(), String> {
    if reorder > MAX_REORDER_DEPTH {
        return Err("VideoToolbox reorder depth is too large".into());
    }
    Ok(())
}

/// How decoded buffers are laid out and what each output picture carries.
#[derive(Clone, Debug)]
struct Layout {
    pixel_format: u32,
    /// Coded size and output rectangle (luma samples).
    coded: (u32, u32),
    crop: (u32, u32, u32, u32),
    chroma: Chroma,
    /// Significant bits per sample (8 = `Yuv8`).
    bits: u32,
    /// Extract alpha channel from packed 4:4:4:4 buffers (ProRes 4444).
    alpha: bool,
    color: filmcraft_color::ColorInfo,
    par: (u32, u32),
}

/// One output-callback result.
enum Output {
    Frame(DecodedFrame),
    Failed(String),
}

/// State shared with the output callback (its `decompressionOutputRefCon`). Boxed by the decoder
/// and kept alive until the session is invalidated.
struct Shared {
    layout: Layout,
    out: Mutex<Vec<Output>>,
}

impl Shared {
    fn push(&self, o: Output) {
        self.out.lock().unwrap_or_else(PoisonError::into_inner).push(o);
    }
}

/// A VideoToolbox session with its callback state. Dropping it invalidates the session before the
/// callback state is freed.
struct Session {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    /// Pointed to by the session's callback record: must outlive `session`.
    shared: Box<Shared>,
}

// SAFETY: a VTDecompressionSession and the CoreMedia objects it uses may be used from any thread
// (Apple: "thread safe"); the decoder owning a `Session` is used by one thread at a time (`&mut
// self`), and the callback state is behind a `Mutex`.
unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session is valid until released; invalidating it guarantees no callback runs
        // afterwards, so `shared` can be freed when this function returns.
        unsafe {
            self.session.wait_for_asynchronous_frames();
            self.session.invalidate();
        }
    }
}

/// The output callback. Never unwinds: panics are caught and reported as a failed frame.
unsafe extern "C-unwind" fn output_callback(
    refcon: *mut c_void,
    frame_refcon: *mut c_void,
    status: i32,
    _flags: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _pts: CMTime,
    _duration: CMTime,
) {
    if refcon.is_null() {
        return;
    }
    // SAFETY: `refcon` is the `Shared` the session was created with; it lives in a `Box` owned by
    // the `Session`, which invalidates the session (no more callbacks) before freeing it.
    let shared = unsafe { &*(refcon as *const Shared) };
    let pts = frame_refcon as isize as i64;
    let r = std::panic::catch_unwind(AssertUnwindSafe(|| {
        if status != 0 {
            return Output::Failed(format!("VideoToolbox decode error {status}"));
        }
        let Some(image) = NonNull::new(image) else {
            return Output::Failed("VideoToolbox dropped a picture".into());
        };
        // SAFETY: VideoToolbox passes a valid image buffer that stays alive for the duration of
        // the callback; we only borrow it here.
        let pb = unsafe { image.as_ref() };
        match copy_out(pb, &shared.layout) {
            Ok(frame) => Output::Frame(DecodedFrame { pts, frame, draft: false }),
            Err(e) => Output::Failed(e),
        }
    }));
    shared.push(r.unwrap_or_else(|_| Output::Failed("panic while reading a decoded picture".into())));
}

/// Unlocks a pixel buffer's base address when dropped.
struct Locked<'a>(&'a CVImageBuffer);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: `copy_out` locked the buffer with the same flags, and it is still alive (borrowed).
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

/// One plane of a locked pixel buffer.
struct PlaneView<'a> {
    data: &'a [u8],
    stride: usize,
    width: usize,
    height: usize,
}

impl<'a> PlaneView<'a> {
    /// `len` bytes of row `y` from byte `x`.
    fn row(&self, y: usize, x: usize, len: usize) -> std::result::Result<&'a [u8], String> {
        let start = y * self.stride + x;
        self.data.get(start..start + len).ok_or_else(|| "plane row out of range".to_string())
    }
}

/// The returned view borrows the lock guard, so it cannot outlive the locked base address.
fn plane<'l>(pb: &CVImageBuffer, _lock: &'l Locked<'_>, i: usize) -> std::result::Result<PlaneView<'l>, String> {
    let base = CVPixelBufferGetBaseAddressOfPlane(pb, i) as *const u8;
    let stride = CVPixelBufferGetBytesPerRowOfPlane(pb, i);
    let (width, height) = (CVPixelBufferGetWidthOfPlane(pb, i), CVPixelBufferGetHeightOfPlane(pb, i));
    if base.is_null() || stride == 0 || height == 0 {
        return Err(format!("decoded picture plane {i} is not mapped"));
    }
    let len = stride.checked_mul(height).ok_or("plane size overflows")?;
    // SAFETY: the buffer's base address is locked while `_lock` lives, and the returned slice
    // borrows `_lock` ('l), so it cannot be used after the unlock; CoreVideo maps
    // `bytes_per_row * height` bytes from each plane's base address.
    let data = unsafe { std::slice::from_raw_parts(base, len) };
    Ok(PlaneView { data, stride, width, height })
}

/// The returned view borrows the lock guard, so it cannot outlive the locked base address.
fn packed_plane<'l>(pb: &CVImageBuffer, _lock: &'l Locked<'_>) -> std::result::Result<PlaneView<'l>, String> {
    let base = CVPixelBufferGetBaseAddress(pb) as *const u8;
    let stride = CVPixelBufferGetBytesPerRow(pb);
    let (width, height) = (CVPixelBufferGetWidth(pb), CVPixelBufferGetHeight(pb));
    if base.is_null() || stride == 0 || height == 0 {
        return Err("decoded picture buffer is not mapped".into());
    }
    let len = stride.checked_mul(height).ok_or("plane size overflows")?;
    // SAFETY: the buffer's base address is locked while `_lock` lives, and the returned slice
    // borrows `_lock` ('l), so it cannot be used after the unlock; CoreVideo maps
    // `bytes_per_row * height` bytes from the base address.
    let data = unsafe { std::slice::from_raw_parts(base, len) };
    Ok(PlaneView { data, stride, width, height })
}

/// Copy a decoded `kCVPixelFormatType_4444AYpCbCr16` (`y416`) buffer into planar 12-bit 4:4:4
/// [`PixelData::Yuv16`] (with optional 12-bit alpha).
fn copy_out_y416(pb: &CVImageBuffer, l: &Layout) -> std::result::Result<VideoFrame, String> {
    let (bw, bh) = (CVPixelBufferGetWidth(pb) as u32, CVPixelBufferGetHeight(pb) as u32);
    let (_, _, w, h) = l.crop;
    if (bw, bh) != (w, h) {
        return Err(format!("decoded picture is {bw}x{bh}, expected {w}x{h}"));
    }
    // SAFETY: `pb` is a valid pixel buffer for the duration of this call (see the callback).
    if unsafe { CVPixelBufferLockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return Err("cannot lock the decoded picture".into());
    }
    let lock = Locked(pb);
    let src = packed_plane(pb, &lock)?;
    let (w, h) = (w as usize, h as usize);
    if src.width < w || src.height < h || src.stride < w * 8 {
        return Err("decoded picture buffer is smaller than the picture".into());
    }
    let shift = 16 - l.bits;
    let (mut yp, mut up, mut vp) = (pool::take_u16(w * h), pool::take_u16(w * h), pool::take_u16(w * h));
    let mut ap = l.alpha.then(|| pool::take_u16(w * h));
    for y in 0..h {
        for px in src.row(y, 0, w * 8)?.as_chunks::<8>().0 {
            let a = u16::from_le_bytes([px[0], px[1]]);
            let yy = u16::from_le_bytes([px[2], px[3]]);
            let cb = u16::from_le_bytes([px[4], px[5]]);
            let cr = u16::from_le_bytes([px[6], px[7]]);
            yp.push(yy >> shift);
            up.push(cb >> shift);
            vp.push(cr >> shift);
            if let Some(alpha) = ap.as_mut() {
                alpha.push(a >> shift);
            }
        }
    }
    drop(lock);
    let data = PixelData::Yuv16 { planes: [Arc::new(yp), Arc::new(up), Arc::new(vp)], chroma: Chroma::C444, bits: l.bits, alpha: ap.map(Arc::new) };
    Ok(VideoFrame { width: w as u32, height: h as u32, data, color: l.color, par: l.par, pts: filmcraft_time::Tick::ZERO })
}

/// Copy a decoded biplanar buffer into a planar frame (deinterleaving chroma, cropping to the
/// output rectangle, shifting 10-bit samples down from the high bits).
fn copy_out(pb: &CVImageBuffer, l: &Layout) -> std::result::Result<VideoFrame, String> {
    let fmt = CVPixelBufferGetPixelFormatType(pb);
    if fmt == Y416 && l.pixel_format == Y416 {
        return copy_out_y416(pb, l);
    }
    if fmt != l.pixel_format || CVPixelBufferGetPlaneCount(pb) != 2 {
        return Err(format!("unexpected decoded pixel format {fmt:#x}"));
    }
    let (bw, bh) = (CVPixelBufferGetWidth(pb) as u32, CVPixelBufferGetHeight(pb) as u32);
    let (cx, cy, w, h) = l.crop;
    // VideoToolbox outputs the cropped picture; a buffer of the coded size is cropped here.
    let (ox, oy) = if (bw, bh) == (w, h) {
        (0, 0)
    } else if (bw, bh) == l.coded && cx + w <= bw && cy + h <= bh {
        (cx, cy)
    } else {
        return Err(format!("decoded picture is {bw}x{bh}, expected {w}x{h}"));
    };
    // SAFETY: `pb` is a valid pixel buffer for the duration of this call (see the callback).
    if unsafe { CVPixelBufferLockBaseAddress(pb, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return Err("cannot lock the decoded picture".into());
    }
    let lock = Locked(pb);
    let (ys, cs) = (plane(pb, &lock, 0)?, plane(pb, &lock, 1)?);
    let (w, h, ox, oy) = (w as usize, h as usize, ox as usize, oy as usize);
    let sub_y = if l.chroma == Chroma::C420 { 2 } else { 1 };
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(sub_y));
    let (cox, coy) = (ox / 2, oy / sub_y);
    let bps = if l.bits > 8 { 2 } else { 1 };
    if ys.width < ox + w || ys.height < oy + h || ys.stride < ys.width * bps || cs.width < cox + cw || cs.height < coy + ch || cs.stride < cs.width * 2 * bps {
        return Err("decoded picture planes are smaller than the picture".into());
    }
    let data = if bps == 1 {
        let mut yp = pool::take_u8(w * h);
        for y in 0..h {
            yp.extend_from_slice(ys.row(oy + y, ox * bps, w * bps)?);
        }
        let (mut u, mut v) = (pool::take_u8(cw * ch), pool::take_u8(cw * ch));
        for y in 0..ch {
            for pair in cs.row(coy + y, cox * 2 * bps, cw * 2 * bps)?.as_chunks::<2>().0 {
                u.push(pair[0]);
                v.push(pair[1]);
            }
        }
        PixelData::Yuv8 { planes: [Arc::new(yp), Arc::new(u), Arc::new(v)], chroma: l.chroma, alpha: None }
    } else {
        let shift = 16 - l.bits;
        let mut yp = pool::take_u16(w * h);
        for y in 0..h {
            yp.extend(ys.row(oy + y, ox * bps, w * bps)?.as_chunks::<2>().0.iter().map(|b| u16::from_ne_bytes([b[0], b[1]]) >> shift));
        }
        let (mut u, mut v) = (pool::take_u16(cw * ch), pool::take_u16(cw * ch));
        for y in 0..ch {
            for q in cs.row(coy + y, cox * 2 * bps, cw * 2 * bps)?.as_chunks::<4>().0 {
                u.push(u16::from_ne_bytes([q[0], q[1]]) >> shift);
                v.push(u16::from_ne_bytes([q[2], q[3]]) >> shift);
            }
        }
        PixelData::Yuv16 { planes: [Arc::new(yp), Arc::new(u), Arc::new(v)], chroma: l.chroma, bits: l.bits, alpha: None }
    };
    drop(lock);
    Ok(VideoFrame { width: w as u32, height: h as u32, data, color: l.color, par: l.par, pts: filmcraft_time::Tick::ZERO })
}

/// The layout for a stream, or why VideoToolbox is not used for it.
fn layout(info: &NalStreamInfo) -> std::result::Result<Layout, String> {
    if info.interlaced {
        return Err("field-coded H.264".into());
    }
    if info.bit_depth_luma != info.bit_depth_chroma || !matches!(info.bit_depth_luma, 8 | 10) {
        return Err(format!("{}-bit luma / {}-bit chroma", info.bit_depth_luma, info.bit_depth_chroma));
    }
    let full = info.color.range == filmcraft_color::Range::Full;
    let ten = info.bit_depth_luma == 10;
    let (chroma, pixel_format) = match (info.chroma_format_idc, ten, full) {
        (1, false, false) => (Chroma::C420, NV12_VIDEO),
        (1, false, true) => (Chroma::C420, NV12_FULL),
        (1, true, false) => (Chroma::C420, P010_VIDEO),
        (1, true, true) => (Chroma::C420, P010_FULL),
        (2, false, false) => (Chroma::C422, NV16_VIDEO),
        (2, false, true) => (Chroma::C422, NV16_FULL),
        (2, true, false) => (Chroma::C422, P210_VIDEO),
        (2, true, true) => (Chroma::C422, P210_FULL),
        (c, ..) => return Err(format!("chroma_format_idc {c}")),
    };
    let (cx, cy, w, h) = info.crop;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || cx.saturating_add(w) > info.coded.0 || cy.saturating_add(h) > info.coded.1 {
        return Err(format!("picture size {w}x{h}"));
    }
    Ok(Layout { pixel_format, coded: info.coded, crop: info.crop, chroma, bits: info.bit_depth_luma, alpha: false, color: info.color, par: info.par })
}

impl Session {
    fn create_session(format: CFRetained<CMFormatDescription>, layout: Layout, require_hw: bool) -> std::result::Result<Session, String> {
        // SAFETY: reading an immutable framework constant.
        let key: &CFString = unsafe {
            if require_hw {
                kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder
            } else {
                kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder
            }
        };
        let spec = CFDictionary::<CFString, CFType>::from_slices(&[key], &[CFBoolean::new(true).as_ref()]);
        let pf = CFNumber::new_i32(layout.pixel_format as i32);
        // SAFETY: reading an immutable framework constant.
        let pf_key: &CFString = unsafe { kCVPixelBufferPixelFormatTypeKey };
        let attrs = CFDictionary::<CFString, CFType>::from_slices(&[pf_key], &[pf.as_ref()]);
        let shared = Box::new(Shared { layout, out: Mutex::new(Vec::new()) });
        let record = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(output_callback),
            decompressionOutputRefCon: &*shared as *const Shared as *mut c_void,
        };
        let mut out: *mut VTDecompressionSession = std::ptr::null_mut();
        // SAFETY: every pointer is valid for the call (VideoToolbox copies the callback record);
        // the refcon points into `shared`, which the returned `Session` keeps alive until the
        // session is invalidated.
        let status = unsafe { VTDecompressionSession::create(None, &format, Some(spec.as_ref()), Some(attrs.as_ref()), &record, NonNull::from(&mut out)) };
        let session = NonNull::new(out).filter(|_| status == 0).ok_or_else(|| format!("VTDecompressionSessionCreate failed ({status})"))?;
        // SAFETY: a created session is returned retained (+1); `CFRetained` takes that reference over.
        let session = unsafe { CFRetained::from_raw(session) };
        Ok(Session { session, format, shared })
    }

    fn new(info: &NalStreamInfo, layout: Layout) -> std::result::Result<Session, String> {
        let format = format_description(info)?;
        Self::create_session(format, layout, true)
    }

    fn new_prores(fourcc: [u8; 4], width: u32, height: u32, layout: Layout) -> std::result::Result<Session, String> {
        static REGISTER_PRO: std::sync::Once = std::sync::Once::new();
        REGISTER_PRO.call_once(|| {
            // SAFETY: thread-safe process-wide registration of Apple's ProRes VideoToolbox decoders.
            unsafe { objc2_video_toolbox::VTRegisterProfessionalVideoWorkflowVideoDecoders() };
        });
        let codec_type = u32::from_be_bytes(fourcc);
        let format = prores_format_description(codec_type, width, height)?;
        // SAFETY: a pure query with no pointer arguments.
        if unsafe { objc2_video_toolbox::VTIsHardwareDecodeSupported(codec_type) }
            && let Ok(s) = Self::create_session(format.clone(), layout.clone(), true)
        {
            return Ok(s);
        }
        // Intel Macs, base M1 Macs, or tiny frames below the Media Engine minimum size: still use
        // Apple's native VideoToolbox ProRes decoder (with hardware enabled if available).
        Self::create_session(format, layout, false)
    }

    /// Submit one sample synchronously (ProRes intra frames): the picture is emitted before return.
    fn decode_sync(&self, sample: &[u8], pts: i64) -> std::result::Result<(), String> {
        let buffer = sample_buffer(sample, pts, &self.format)?;
        let mut info = VTDecodeInfoFlags(0);
        // SAFETY: the session and sample buffer are valid; the frame refcon carries the pts.
        let status = unsafe { self.session.decode_frame(&buffer, VTDecodeFrameFlags(0), pts as isize as *mut c_void, &mut info) };
        if status != 0 {
            return Err(format!("VTDecompressionSessionDecodeFrame failed ({status})"));
        }
        Ok(())
    }

    /// Submit one length-prefixed access unit (asynchronous decompression: its picture arrives
    /// through the callback, possibly after this returns).
    fn submit(&self, sample: &[u8], pts: i64) -> std::result::Result<(), String> {
        let buffer = sample_buffer(sample, pts, &self.format)?;
        let mut info = VTDecodeInfoFlags(0);
        // SAFETY: the session and sample buffer are valid (VideoToolbox retains the sample buffer
        // for as long as it needs it); the frame refcon is not a pointer, it carries the pts.
        let status =
            unsafe { self.session.decode_frame(&buffer, VTDecodeFrameFlags::Frame_EnableAsynchronousDecompression, pts as isize as *mut c_void, &mut info) };
        if status != 0 {
            return Err(format!("VTDecompressionSessionDecodeFrame failed ({status})"));
        }
        Ok(())
    }

    /// Wait until every submitted picture has been emitted.
    fn wait(&self) {
        // SAFETY: the session is valid.
        unsafe { self.session.wait_for_asynchronous_frames() };
    }

    /// What the callback produced so far.
    fn take(&self) -> Vec<Output> {
        std::mem::take(&mut *self.shared.out.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Access units decoding at once (asynchronous decompression overlaps decoding a picture with
/// copying out the previous one).
const MAX_IN_FLIGHT: usize = 2;

/// A `CMVideoFormatDescription` for a ProRes fourcc and picture dimensions.
fn prores_format_description(codec_type: u32, width: u32, height: u32) -> std::result::Result<CFRetained<CMFormatDescription>, String> {
    let mut out: *const CMFormatDescription = std::ptr::null();
    // SAFETY: `out` is a valid stack pointer; CoreMedia creates a retained format description.
    let status = unsafe { CMVideoFormatDescriptionCreate(None, codec_type, width as i32, height as i32, None, NonNull::from(&mut out)) };
    let fd =
        NonNull::new(out as *mut CMFormatDescription).filter(|_| status == 0).ok_or_else(|| format!("CMVideoFormatDescriptionCreate failed ({status})"))?;
    // SAFETY: a "Create" function returns the description retained (+1); `CFRetained` takes it over.
    Ok(unsafe { CFRetained::from_raw(fd) })
}

/// A `CMVideoFormatDescription` from the record's parameter sets.
fn format_description(info: &NalStreamInfo) -> std::result::Result<CFRetained<CMFormatDescription>, String> {
    let mut ptrs: Vec<NonNull<u8>> = Vec::with_capacity(info.parameter_sets.len());
    let mut sizes: Vec<usize> = Vec::with_capacity(info.parameter_sets.len());
    for p in &info.parameter_sets {
        ptrs.push(NonNull::new(p.as_ptr() as *mut u8).ok_or("empty parameter set")?);
        sizes.push(p.len());
    }
    let ptr_array = NonNull::new(ptrs.as_mut_ptr()).ok_or("no parameter sets")?;
    let size_array = NonNull::new(sizes.as_mut_ptr()).ok_or("no parameter sets")?;
    let mut out: *const CMFormatDescription = std::ptr::null();
    let ls = info.length_size as i32;
    // SAFETY: `ptrs` / `sizes` hold `len` valid (pointer, size) pairs into `info.parameter_sets`,
    // which outlive the call; CoreMedia copies the parameter sets.
    let status = unsafe {
        match info.codec {
            NalCodec::H264 => CMVideoFormatDescriptionCreateFromH264ParameterSets(None, ptrs.len(), ptr_array, size_array, ls, NonNull::from(&mut out)),
            NalCodec::Hevc => CMVideoFormatDescriptionCreateFromHEVCParameterSets(None, ptrs.len(), ptr_array, size_array, ls, None, NonNull::from(&mut out)),
        }
    };
    let fd = NonNull::new(out as *mut CMFormatDescription).filter(|_| status == 0).ok_or_else(|| format!("bad parameter sets for VideoToolbox ({status})"))?;
    // SAFETY: a "Create" function returns the description retained (+1); `CFRetained` takes it over.
    Ok(unsafe { CFRetained::from_raw(fd) })
}

/// A ready `CMSampleBuffer` holding a copy of `sample`.
fn sample_buffer(sample: &[u8], pts: i64, format: &CMFormatDescription) -> std::result::Result<CFRetained<CMSampleBuffer>, String> {
    if sample.is_empty() {
        return Err("empty sample".into());
    }
    let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
    // SAFETY: CoreMedia allocates (AssureMemoryNow) a block of `len` bytes with the default
    // allocator; no external memory is referenced.
    let status = unsafe {
        CMBlockBuffer::create_with_memory_block(
            None,
            std::ptr::null_mut(),
            sample.len(),
            None,
            std::ptr::null(),
            0,
            sample.len(),
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        )
    };
    let block = NonNull::new(block).filter(|_| status == 0).ok_or_else(|| format!("CMBlockBufferCreateWithMemoryBlock failed ({status})"))?;
    // SAFETY: created retained (+1).
    let block = unsafe { CFRetained::from_raw(block) };
    let src = NonNull::new(sample.as_ptr() as *mut c_void).ok_or("empty sample")?;
    // SAFETY: copies `len` bytes from `sample` into the block, which holds exactly `len` bytes.
    let status = unsafe { CMBlockBuffer::replace_data_bytes(src, &block, 0, sample.len()) };
    if status != 0 {
        return Err(format!("CMBlockBufferReplaceDataBytes failed ({status})"));
    }
    let invalid = CMTime { value: 0, timescale: 0, flags: CMTimeFlags(0), epoch: 0 };
    let timing = CMSampleTimingInfo {
        duration: invalid,
        presentationTimeStamp: CMTime { value: pts, timescale: 1, flags: CMTimeFlags::Valid, epoch: 0 },
        decodeTimeStamp: invalid,
    };
    let size = sample.len();
    let mut out: *mut CMSampleBuffer = std::ptr::null_mut();
    // SAFETY: one sample with one timing entry and one size entry, all pointing at locals that
    // outlive the call; the sample buffer retains the block buffer and format description.
    let status = unsafe { CMSampleBuffer::create_ready(None, Some(&block), Some(format), 1, 1, &timing, 1, &size, NonNull::from(&mut out)) };
    let out = NonNull::new(out).filter(|_| status == 0).ok_or_else(|| format!("CMSampleBufferCreateReady failed ({status})"))?;
    // SAFETY: created retained (+1).
    Ok(unsafe { CFRetained::from_raw(out) })
}

/// Whether VideoToolbox reports a hardware decoder for the codec at all.
pub fn hardware_available(codec: NalCodec) -> bool {
    let t = match codec {
        NalCodec::H264 => u32::from_be_bytes(*b"avc1"),
        NalCodec::Hevc => u32::from_be_bytes(*b"hvc1"),
    };
    // SAFETY: a pure query with no pointer arguments.
    unsafe { objc2_video_toolbox::VTIsHardwareDecodeSupported(t) }
}

/// The VideoToolbox decoder for one `avcC` / `hvcC` stream.
pub struct VtDecoder {
    info: NalStreamInfo,
    layout: Layout,
    /// `None` after a reset until the next sample (a fresh session per decoding run).
    session: Option<Session>,
    /// Decoded pictures waiting for presentation order (sorted by pts).
    pending: Vec<DecodedFrame>,
    /// Presentation times of submitted access units whose picture has not arrived yet.
    in_flight: Vec<i64>,
    /// The run started at a CRA / BLA picture: its RASL pictures are not decodable and are left
    /// out (as the software decoder does).
    skip_rasl: bool,
    first: bool,
    /// Test hook: fail every decode once this many samples were fed.
    fail_after: Option<u64>,
    fed: u64,
    name: &'static str,
}

impl VtDecoder {
    /// A decoder for the stream, or why VideoToolbox does not take it (unsupported format, no
    /// hardware decoder, session creation failed).
    pub fn new(info: NalStreamInfo) -> std::result::Result<Self, String> {
        validate_reorder_depth(info.reorder)?;
        let layout = layout(&info)?;
        if !hardware_available(info.codec) {
            return Err("no hardware decoder".into());
        }
        // Create the session now so unsupported streams are declined up front.
        let session = Session::new(&info, layout.clone())?;
        let name = match info.codec {
            NalCodec::H264 => "VideoToolbox H.264",
            NalCodec::Hevc => "VideoToolbox HEVC",
        };
        Ok(Self {
            info,
            layout,
            session: Some(session),
            pending: Vec::new(),
            in_flight: Vec::new(),
            skip_rasl: false,
            first: true,
            fail_after: None,
            fed: 0,
            name,
        })
    }

    /// Test hook: from the `n`-th sample on, every decode fails as a lost session would.
    pub fn fail_after(&mut self, n: u64) {
        self.fail_after = Some(n);
    }

    fn insert(&mut self, f: DecodedFrame) {
        let at = self.pending.partition_point(|p| p.pts <= f.pts);
        self.pending.insert(at, f);
    }

    /// Pictures that are due: everything beyond the reorder depth, smallest pts first.
    fn bump(&mut self) -> Vec<DecodedFrame> {
        let mut out = Vec::new();
        // A picture still decoding counts towards the depth and may come before the waiting ones.
        while self.pending.len() + self.in_flight.len() > self.info.reorder {
            let first = self.pending.first().map(|f| f.pts);
            match (first, self.in_flight.iter().min()) {
                (Some(p), Some(&q)) if q < p => break,
                (Some(_), _) => out.push(self.pending.remove(0)),
                (None, _) => break,
            }
        }
        out
    }

    /// Move the callback's pictures into the reorder buffer.
    fn collect(&mut self) -> std::result::Result<(), String> {
        let Some(session) = self.session.as_ref() else { return Ok(()) };
        for o in session.take() {
            match o {
                Output::Frame(f) => {
                    if let Some(i) = self.in_flight.iter().position(|&p| p == f.pts) {
                        self.in_flight.swap_remove(i);
                    }
                    self.insert(f);
                }
                Output::Failed(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl VideoDecoder for VtDecoder {
    fn decode(&mut self, sample: &[u8], pts: i64) -> Result<Vec<DecodedFrame>> {
        self.fed += 1;
        if self.fail_after.is_some_and(|n| self.fed > n) {
            return Err(CodecError::Decode("VideoToolbox session failed (test hook)".into()));
        }
        if self.info.codec == NalCodec::Hevc {
            let types = self.info.nal_types(sample);
            let irap = types.iter().any(|t| (16..=23).contains(t));
            if irap {
                // CRA / BLA starting a run: its RASL pictures reference pictures we never decoded.
                self.skip_rasl = self.first && types.iter().any(|t| (16..=21).contains(t) && !(19..=20).contains(t));
            } else if self.skip_rasl && types.iter().any(|t| matches!(t, 8 | 9)) {
                self.first = false;
                return Ok(Vec::new());
            }
        }
        self.first = false;
        if self.session.is_none() {
            self.session = Some(Session::new(&self.info, self.layout.clone()).map_err(CodecError::Decode)?);
        }
        let Some(session) = self.session.as_ref() else {
            return Err(CodecError::Decode("no VideoToolbox session".into()));
        };
        session.submit(sample, pts).map_err(CodecError::Decode)?;
        self.in_flight.push(pts);
        if self.in_flight.len() > MAX_IN_FLIGHT {
            session.wait();
        }
        self.collect().map_err(CodecError::Decode)?;
        Ok(self.bump())
    }

    fn flush(&mut self) -> Vec<DecodedFrame> {
        if let Some(s) = self.session.as_ref() {
            s.wait();
        }
        if let Err(e) = self.collect() {
            log::warn!("{}: {e} while flushing", self.name);
        }
        self.in_flight.clear();
        std::mem::take(&mut self.pending)
    }

    fn reset(&mut self) {
        // A fresh session per run (made on the next sample): no reference pictures survive a seek.
        self.session = None;
        self.pending.clear();
        self.in_flight.clear();
        self.skip_rasl = false;
        self.first = true;
    }

    fn name(&self) -> &str {
        self.name
    }

    fn is_random_access(&self, sample: &[u8]) -> Option<bool> {
        self.info.is_random_access(sample)
    }

    fn is_disposable(&self, sample: &[u8]) -> bool {
        self.info.is_disposable(sample)
    }
}

/// VideoToolbox decoder for Apple ProRes 422 and ProRes 4444 (with optional alpha).
///
/// Uses Apple Silicon's ProRes Media Engine hardware when available, or Apple's native
/// VideoToolbox ProRes decoder on Intel and base M1 Macs, falling back transparently to the
/// pure-Rust ProRes decoder on any frame error or unsupported stream feature (such as interlaced).
pub struct ProResVtDecoder {
    width: u32,
    height: u32,
    entry: filmcraft_isobmff::SampleEntry,
    session: Option<Session>,
    sw: Option<Box<dyn VideoDecoder>>,
    name: &'static str,
}

impl ProResVtDecoder {
    /// Create a VideoToolbox ProRes decoder for `entry`, or explain why VideoToolbox declines it.
    pub fn new(entry: &filmcraft_isobmff::SampleEntry) -> std::result::Result<Self, String> {
        let filmcraft_isobmff::CodecConfig::ProRes { fourcc } = &entry.codec else {
            return Err("not a ProRes stream".into());
        };
        let (width, height) = entry.video.as_ref().map_or((0, 0), |v| (u32::from(v.width), u32::from(v.height)));
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(format!("picture size {width}x{height}"));
        }
        let (pixel_format, chroma, bits, alpha, name) = match &fourcc.0 {
            b"apco" | b"apcs" | b"apcn" | b"apch" => (P210_VIDEO, Chroma::C422, 10, false, "VideoToolbox ProRes 422"),
            b"ap4h" | b"ap4x" => (Y416, Chroma::C444, 12, true, "VideoToolbox ProRes 4444"),
            _ => return Err("unsupported ProRes fourcc".into()),
        };
        let layout = Layout {
            pixel_format,
            coded: (width, height),
            crop: (0, 0, width, height),
            chroma,
            bits,
            alpha,
            color: filmcraft_color::ColorInfo::REC709,
            par: (1, 1),
        };
        let session = Session::new_prores(fourcc.0, width, height, layout)?;
        Ok(Self { width, height, entry: entry.clone(), session: Some(session), sw: None, name })
    }

    fn decode_vt(&self, sample: &[u8], pts: i64) -> std::result::Result<DecodedFrame, String> {
        let hdr = craft_video::prores::probe(sample).map_err(|e| e.to_string())?;
        if hdr.interlace != craft_video::prores::Interlace::Progressive {
            return Err("interlaced ProRes".into());
        }
        if u32::from(hdr.width) != self.width || u32::from(hdr.height) != self.height {
            return Err(format!("ProRes frame size {}x{} differs from track {}x{}", hdr.width, hdr.height, self.width, self.height));
        }
        let session = self.session.as_ref().ok_or("no VideoToolbox session")?;
        session.decode_sync(sample, pts)?;
        let mut out = session.take();
        if out.len() != 1 {
            return Err(format!("expected 1 ProRes picture, got {}", out.len()));
        }
        let mut decoded = match out.remove(0) {
            Output::Frame(f) => f,
            Output::Failed(e) => return Err(e),
        };
        let mut color = filmcraft_color::ColorInfo::REC709;
        if let Some(m) = filmcraft_color::Matrix::from_code(hdr.color.matrix) {
            color.matrix = m;
        }
        if let Some(t) = filmcraft_color::Transfer::from_code(hdr.color.transfer) {
            color.transfer = t;
        }
        decoded.frame.color = color;
        if hdr.alpha == craft_video::prores::AlphaType::None
            && let PixelData::Yuv16 { alpha, .. } = &mut decoded.frame.data
        {
            *alpha = None;
        }
        Ok(decoded)
    }

    fn fall_back(&mut self, err: String, sample: &[u8], pts: i64) -> Result<Vec<DecodedFrame>> {
        log::warn!("{} failed ({err}); continuing with the software decoder", self.name);
        filmcraft_codecs::hw::note_hw_fallback();
        self.session = None;
        let mut sw = filmcraft_codecs::software_video_decoder(&self.entry).map_err(|e| CodecError::Decode(format!("{err}; no software decoder: {e}")))?;
        let out = sw.decode(sample, pts);
        self.sw = Some(sw);
        out
    }
}

impl VideoDecoder for ProResVtDecoder {
    fn decode(&mut self, sample: &[u8], pts: i64) -> Result<Vec<DecodedFrame>> {
        if let Some(sw) = self.sw.as_mut() {
            return sw.decode(sample, pts);
        }
        match self.decode_vt(sample, pts) {
            Ok(frame) => {
                filmcraft_codecs::hw::note_hw_frames(1);
                Ok(vec![frame])
            }
            Err(e) => self.fall_back(e, sample, pts),
        }
    }

    fn flush(&mut self) -> Vec<DecodedFrame> {
        self.sw.as_mut().map_or_else(Vec::new, |sw| sw.flush())
    }

    fn reset(&mut self) {
        if let Some(sw) = self.sw.as_mut() {
            sw.reset();
        }
    }

    fn name(&self) -> &str {
        self.sw.as_ref().map_or(self.name, |sw| sw.name())
    }

    fn intra_only(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_depth_matches_supported_stream_limits() {
        assert!(validate_reorder_depth(MAX_REORDER_DEPTH).is_ok());
        assert!(validate_reorder_depth(MAX_REORDER_DEPTH + 1).is_err());
    }

    fn prores_sample(profile: craft_video::prores::Profile, w: u32, h: u32, alpha: bool) -> (filmcraft_isobmff::SampleEntry, Vec<u8>) {
        let mut cfg = craft_video::prores::EncoderConfig::new(profile, w, h);
        cfg.encode_alpha = alpha;
        let mut enc = craft_video::prores::Encoder::with_config(cfg);
        let chroma = profile.chroma();
        let mut fr = craft_video::prores::Frame::new(w, h, chroma, 10, alpha).unwrap();
        let cw = if chroma == craft_video::prores::ChromaFormat::Yuv422 { w as usize / 2 } else { w as usize };
        for y in 0..h as usize {
            for x in 0..w as usize {
                fr.y[y * w as usize + x] = (64 + ((x * 5 + y * 9) % 800)) as u16;
                if let Some(a) = fr.alpha.as_deref_mut() {
                    a[y * w as usize + x] = if x < (w as usize / 4) {
                        0
                    } else if x < (w as usize / 2) {
                        512
                    } else {
                        1023
                    };
                }
            }
            for x in 0..cw {
                fr.cb[y * cw + x] = (200 + ((x * 7 + y * 3) % 600)) as u16;
                fr.cr[y * cw + x] = (220 + ((x * 3 + y * 11) % 600)) as u16;
            }
        }
        let sample = enc.encode(&fr).unwrap();
        let entry = filmcraft_isobmff::SampleEntry::prores(filmcraft_isobmff::FourCc(profile.fourcc()), w as u16, h as u16);
        (entry, sample)
    }

    fn max_diff_scaled(a: &[u16], a_bits: u32, b: &[u16], b_bits: u32) -> i32 {
        assert_eq!(a.len(), b.len());
        let a_max = ((1u32 << a_bits) - 1) as f64;
        let b_max = ((1u32 << b_bits) - 1) as f64;
        a.iter().zip(b).map(|(&x, &y)| (((x as f64 / a_max) - (y as f64 / b_max)).abs() * 1023.0).round() as i32).max().unwrap_or(0)
    }

    #[test]
    fn prores_422_and_4444_alpha_match_software() {
        for (w, h) in [(128u32, 64u32), (640, 360)] {
            for (profile, alpha) in [
                (craft_video::prores::Profile::Standard, false),
                (craft_video::prores::Profile::Hq, false),
                (craft_video::prores::Profile::P4444, false),
                (craft_video::prores::Profile::P4444, true),
            ] {
                let (entry, sample) = prores_sample(profile, w, h, alpha);
                let mut vt = ProResVtDecoder::new(&entry).expect("VideoToolbox ProRes session");
                assert!(vt.intra_only());
                let mut sw = filmcraft_codecs::software_video_decoder(&entry).unwrap();
                let a = vt.decode(&sample, 42).unwrap();
                let b = sw.decode(&sample, 42).unwrap();
                assert_eq!(a.len(), 1);
                assert_eq!(b.len(), 1);
                assert!(vt.name().starts_with("VideoToolbox"), "stayed on VideoToolbox: {}", vt.name());
                assert_eq!(a[0].pts, 42);
                assert_eq!((a[0].frame.width, a[0].frame.height), (b[0].frame.width, b[0].frame.height));
                assert_eq!(a[0].frame.color, b[0].frame.color);
                let (PixelData::Yuv16 { planes: pa, chroma: ca, bits: ba, alpha: aa }, PixelData::Yuv16 { planes: pb, chroma: cb, bits: bb, alpha: ab }) =
                    (&a[0].frame.data, &b[0].frame.data)
                else {
                    panic!("expected Yuv16");
                };
                assert_eq!(ca, cb);
                for c in 0..3 {
                    let d = max_diff_scaled(&pa[c], *ba, &pb[c], *bb);
                    assert!(d <= 4, "{profile:?} {w}x{h} alpha={alpha} plane {c} max diff {d} (ba={ba}, bb={bb})");
                }
                assert_eq!(aa.is_some(), alpha, "{profile:?} alpha presence");
                assert_eq!(ab.is_some(), alpha);
                if let (Some(aa), Some(ab)) = (aa, ab) {
                    let d = max_diff_scaled(aa, *ba, ab, *bb);
                    assert!(d <= 4, "{profile:?} {w}x{h} alpha max diff {d} (ba={ba}, bb={bb})");
                }
            }
        }
    }
}
