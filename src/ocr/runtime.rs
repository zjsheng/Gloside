//! Minimal dynamically loaded ONNX Runtime API. The worker owns the DLL for
//! its entire lifetime. No provider or model paths are compiled into the binary.
use ort_sys::*;
use std::{
    ffi::{CStr, CString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
type Result<T> = std::result::Result<T, &'static str>;
type Handle = *mut std::ffi::c_void;
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(path: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const i8) -> Handle;
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
macro_rules! call {
 ($api:expr,$name:ident,$($arg:expr),*) => {{
  let api=$api;
  let status=api.$name.ok_or("incompatible ONNX Runtime")?($($arg),*);
  if !status.is_null(){
   api.ReleaseStatus.unwrap()(status);
   return Err(stringify!($name));
  }
 }}
}
// Own every allocated Ort object, including intermediate tensors, on error paths.
struct Owned<T>(*mut T, unsafe extern "C" fn(*mut T));
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
pub struct Runtime {
    api: &'static OrtApi,
    env: Owned<OrtEnv>,
    dll: Handle,
}
impl Runtime {
    pub fn open(dir: &Path) -> Result<Self> {
        let dll_path = dir.join("onnxruntime.dll");
        if !dll_path.is_absolute() {
            return Err("absolute runtime path required");
        }
        // Only the DLL directory and System32 participate in resolving dependencies.
        unsafe {
            let dll = LoadLibraryExW(wide(&dll_path).as_ptr(), null_mut(), 0x900);
            if dll.is_null() {
                return Err("missing ONNX Runtime or dependency");
            }
            let symbol = GetProcAddress(dll, c"OrtGetApiBase".as_ptr());
            if symbol.is_null() {
                return Err("invalid ONNX Runtime");
            }
            let get_base: unsafe extern "system" fn() -> *const OrtApiBase =
                std::mem::transmute(symbol);
            let base = get_base().as_ref().ok_or("missing ONNX API base")?;
            let api = base.GetApi.ok_or("missing API")?(ORT_API_VERSION)
                .as_ref()
                .ok_or("incompatible ONNX Runtime")?;
            let mut env = null_mut();
            call!(
                api,
                CreateEnv,
                OrtLoggingLevel::ORT_LOGGING_LEVEL_FATAL,
                c"gloside".as_ptr(),
                &mut env
            );
            let env = Owned(env, api.ReleaseEnv.unwrap());
            call!(api, DisableTelemetryEvents, env.0);
            Ok(Self { api, env, dll })
        }
    }
    pub fn session(&self, model: &Path, gpu: bool) -> Result<Session<'_>> {
        let a = self.api;
        unsafe {
            let mut options = null_mut();
            call!(a, CreateSessionOptions, &mut options);
            let opts = Owned(options, a.ReleaseSessionOptions.unwrap());
            call!(a, DisableMemPattern, opts.0);
            call!(a, SetIntraOpNumThreads, opts.0, if gpu { 2 } else { 4 });
            call!(a, SetInterOpNumThreads, opts.0, 1);
            call!(
                a,
                AddSessionConfigEntry,
                opts.0,
                c"session.intra_op.allow_spinning".as_ptr(),
                c"0".as_ptr()
            );
            if gpu {
                let sym = GetProcAddress(
                    self.dll,
                    c"OrtSessionOptionsAppendExecutionProvider_DML".as_ptr(),
                );
                if sym.is_null() {
                    return Err("DirectML provider unavailable");
                }
                let append: unsafe extern "system" fn(*mut OrtSessionOptions, i32) -> OrtStatusPtr =
                    std::mem::transmute(sym);
                let status = append(opts.0, 0);
                if !status.is_null() {
                    a.ReleaseStatus.unwrap()(status);
                    return Err("DirectML initialization failed");
                }
            }
            let mut session = null_mut();
            call!(
                a,
                CreateSession,
                self.env.0,
                wide(model).as_ptr(),
                opts.0,
                &mut session
            );
            let session = Owned(session, a.ReleaseSession.unwrap());
            let mut allocator = null_mut();
            call!(a, GetAllocatorWithDefaultOptions, &mut allocator);
            let mut name = null_mut();
            call!(a, SessionGetOutputName, session.0, 0, allocator, &mut name);
            let output = CStr::from_ptr(name).to_owned();
            call!(a, AllocatorFree, allocator, name.cast());
            let mut mem = null_mut();
            call!(
                a,
                CreateCpuMemoryInfo,
                OrtAllocatorType::OrtArenaAllocator,
                OrtMemType::OrtMemTypeDefault,
                &mut mem
            );
            Ok(Session {
                runtime: self,
                session,
                mem: Owned(mem, a.ReleaseMemoryInfo.unwrap()),
                output,
            })
        }
    }
}
pub struct Session<'a> {
    runtime: &'a Runtime,
    session: Owned<OrtSession>,
    mem: Owned<OrtMemoryInfo>,
    output: CString,
}
impl Session<'_> {
    pub fn run<T>(
        &self,
        pixels: &mut [f32],
        shape: [i64; 4],
        read: impl FnOnce(&[f32], &[i64]) -> Result<T>,
    ) -> Result<T> {
        let a = self.runtime.api;
        unsafe {
            let mut input = null_mut();
            let mut output = null_mut();
            let float = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
            call!(
                a,
                CreateTensorWithDataAsOrtValue,
                self.mem.0,
                pixels.as_mut_ptr().cast(),
                std::mem::size_of_val(pixels),
                shape.as_ptr(),
                4,
                float,
                &mut input
            );
            let input = Owned(input, a.ReleaseValue.unwrap());
            call!(
                a,
                Run,
                self.session.0,
                null(),
                &c"x".as_ptr(),
                &input.0.cast_const(),
                1,
                &self.output.as_ptr(),
                1,
                &mut output
            );
            let output = Owned(output, a.ReleaseValue.unwrap());
            let mut info = null_mut();
            call!(a, GetTensorTypeAndShape, output.0, &mut info);
            let info = Owned(info, a.ReleaseTensorTypeAndShapeInfo.unwrap());
            let mut ty = ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED;
            call!(a, GetTensorElementType, info.0, &mut ty);
            if ty != float {
                return Err("expected float output");
            }
            let mut n = 0;
            call!(a, GetDimensionsCount, info.0, &mut n);
            if !(3..=4).contains(&n) {
                return Err("unexpected tensor rank");
            }
            let mut dims = [0i64; 4];
            call!(a, GetDimensions, info.0, dims.as_mut_ptr(), n);
            let mut len = 0;
            call!(a, GetTensorShapeElementCount, info.0, &mut len);
            if len == 0 || len > isize::MAX as usize / 4 || dims[..n].iter().any(|&v| v <= 0) {
                return Err("invalid output dimensions");
            }
            let mut data = null_mut();
            call!(a, GetTensorMutableData, output.0, &mut data);
            if data.is_null() {
                return Err("empty tensor");
            }
            // The callback must finish before the owning output tensor is released.
            read(
                std::slice::from_raw_parts(data.cast::<f32>(), len),
                &dims[..n],
            )
        }
    }
}
