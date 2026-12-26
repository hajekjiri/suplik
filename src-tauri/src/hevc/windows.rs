//! The H.264 encoder of Windows (Media Foundation). It is not in the N editions and on servers, so nothing from it may be
//! linked: the program would not even start there. Only the software encoder is used, it is the same on every computer.
use super::{Encoder, Packet, Shape};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::OnceLock;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{HRESULT, Interface, PCSTR, Result as Win, s, w};

type Make = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type MakeBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
struct Api { media_type: Make, sample: Make, buffer: MakeBuffer }
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dll = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let find = |name: PCSTR| GetProcAddress(dll, name);
        let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(s!("MFStartup"))?);
        start(MF_VERSION, 1).ok().ok()?; // 1: without sockets
        type Any = unsafe extern "system" fn() -> isize;
        let make = |name| find(name).map(|f| std::mem::transmute::<Any, Make>(f));
        Some(Api { media_type: make(s!("MFCreateMediaType"))?, sample: make(s!("MFCreateSample"))?, buffer: std::mem::transmute::<Any, MakeBuffer>(find(s!("MFCreateMemoryBuffer"))?) })
    }).as_ref()
}
unsafe fn made<T: Interface>(f: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Win<T> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok()?;
    Ok(unsafe { T::from_raw(p) })
}
impl Api {
    unsafe fn new_type(&self, subtype: &windows::core::GUID, s: Shape, colours: bool) -> Win<IMFMediaType> {
        unsafe {
            let t: IMFMediaType = made(|p| (self.media_type)(p))?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(s.w) << 32 | u64::from(s.h))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, (((s.fps * 1000.0).round() as u64) << 32) | 1000)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            if !colours { return Ok(t) }
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            Ok(t)
        }
    }
    unsafe fn new_sample(&self, len: u32) -> Win<(IMFSample, IMFMediaBuffer)> {
        unsafe {
            let (s, b): (IMFSample, IMFMediaBuffer) = (made(|p| (self.sample)(p))?, made(|p| (self.buffer)(len, p))?);
            s.AddBuffer(&b)?;
            Ok((s, b))
        }
    }
}

/// COM for as long as the encoder lives; every successful start needs its end on the same thread.
struct Com;
impl Com { fn start() -> Win<Self> { unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().map(|()| Self) } }
impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }

pub fn encoder(s: Shape) -> Result<Box<dyn Encoder>, String> {
    let api = api().ok_or("Media Foundation is missing")?;
    // The second try asks for less: colours are also in the header we write, and Main does nearly as well as High.
    unsafe { Mft::new(api, s, true).or_else(|_| Mft::new(api, s, false)) }.map(|m| Box::new(m) as Box<dyn Encoder>).map_err(|e| format!("H.264 encoder: {e}"))
}

struct Mft { api: &'static Api, mft: IMFTransform, own_samples: bool, room: u32, length: i64, _com: Com } // in this order: COM ends last
impl Mft {
    unsafe fn new(api: &'static Api, s: Shape, best: bool) -> Win<Self> {
        unsafe {
            let com = Com::start()?;
            let mft: IMFTransform = CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            // Settings are wishes: an encoder that does not know one still works.
            if let Ok(c) = mft.cast::<ICodecAPI>() {
                for (key, value) in [(CODECAPI_AVEncCommonQualityVsSpeed, 20u32), (CODECAPI_AVEncMPVDefaultBPictureCount, 0), (CODECAPI_AVEncMPVGOPSize, (s.fps * 1.5).ceil() as u32)] { let _ = c.SetValue(&key, &VARIANT::from(value)); }
            }
            let out = api.new_type(&MFVideoFormat_H264, s, best)?;
            // Generous, it goes only to memory: about 13 Mb/s for Full HD.
            out.SetUINT32(&MF_MT_AVG_BITRATE, (f64::from(s.w * s.h) * s.fps.min(60.0) * 0.2).clamp(2e6, 30e6) as u32)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, (if best { eAVEncH264VProfile_High } else { eAVEncH264VProfile_Main }).0 as u32)?;
            mft.SetOutputType(0, &out, 0)?;
            let input = api.new_type(&MFVideoFormat_NV12, s, best)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, s.w)?;
            mft.SetInputType(0, &input, 0)?;
            let info = mft.GetOutputStreamInfo(0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { api, mft, own_samples: info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0, room: info.cbSize.max(s.w * s.h * 3 / 2), length: (1e7 / s.fps) as i64, _com: com })
        }
    }
    unsafe fn put(&mut self, nv12: &[u8], time: i64) -> Win<Vec<Packet>> {
        unsafe {
            let (sample, buffer) = self.api.new_sample(nv12.len() as u32)?;
            let mut p = std::ptr::null_mut();
            buffer.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), p, nv12.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(nv12.len() as u32)?;
            sample.SetSampleTime((time * 1000 + 4) / 9)?; // units of 100 ns
            sample.SetSampleDuration(self.length)?;
            let mut out = vec![];
            if let Err(e) = self.mft.ProcessInput(0, &sample, 0) {
                if e.code() != MF_E_NOTACCEPTING { return Err(e) }
                out = self.take()?;
                self.mft.ProcessInput(0, &sample, 0)?;
            }
            out.extend(self.take()?);
            Ok(out)
        }
    }
    /// Everything that is ready.
    unsafe fn take(&mut self) -> Win<Vec<Packet>> {
        unsafe {
            let (mut out, mut changes) = (vec![], 0);
            loop {
                let sample = if self.own_samples { None } else { Some(self.api.new_sample(self.room)?.0) };
                let mut data = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(sample), ..Default::default() }];
                let mut status = 0;
                let done = self.mft.ProcessOutput(0, &mut data, &mut status);
                let [MFT_OUTPUT_DATA_BUFFER { pSample, pEvents, .. }] = data;
                drop(ManuallyDrop::into_inner(pEvents));
                let sample = ManuallyDrop::into_inner(pSample);
                match done {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(out),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE && changes < 4 => { changes += 1; let t = self.mft.GetOutputAvailableType(0, 0)?; self.mft.SetOutputType(0, &t, 0)?; continue }
                    done => done?,
                }
                let Some(sample) = sample else { continue };
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut p, mut len) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut p, None, Some(&mut len))?;
                let mut bytes = std::slice::from_raw_parts(p, len as usize).to_vec();
                buffer.Unlock()?;
                let time = (sample.GetSampleTime()? * 9 + 500) / 1000;
                let key = super::mux::units(&bytes).any(|u| u[0] & 31 == 5);
                // Parameter sets usually come with the key picture; if not, the encoder keeps them aside.
                if key && !super::mux::units(&bytes).any(|u| u[0] & 31 == 7) {
                    let (t, mut header, mut len) = (self.mft.GetOutputCurrentType(0)?, vec![0; 1024], 0);
                    t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, Some(&mut len))?;
                    header.truncate(len as usize);
                    bytes.splice(0..0, header);
                }
                if !bytes.is_empty() { out.push(Packet { time, key, data: bytes }) }
            }
        }
    }
}
impl Encoder for Mft {
    fn encode(&mut self, nv12: &[u8], time: i64) -> Result<Vec<Packet>, String> { unsafe { self.put(nv12, time) }.map_err(super::text) }
    fn finish(&mut self) -> Result<Vec<Packet>, String> {
        unsafe {
            self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0).and_then(|()| self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)).and_then(|()| self.take()).map_err(super::text)
        }
    }
}
