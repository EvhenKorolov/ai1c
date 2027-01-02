//! Модуль клиента RDP. Его загружает mstsc.exe или другая программа с тем же компонентом Windows.
use crate::io::{Cable, pipe_name};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED, HMODULE};
use windows::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW};
use windows::Win32::System::RemoteDesktop::*;
use windows::core::{BOOL, BSTR, GUID, HRESULT, Interface, OutRef, PCWSTR, Ref, Result, implement};

/// Сколько байт может ждать отправки помощнику. Если он завис, клиент RDP не должен копить их вечно.
const QUEUE: usize = 128 << 20;

#[implement(IWTSPlugin)]
struct Plugin;

impl IWTSPlugin_Impl for Plugin_Impl {
    fn Initialize(&self, m: Ref<IWTSVirtualChannelManager>) -> Result<()> {
        let back: IWTSListenerCallback = Listener.into();
        unsafe { m.ok()?.CreateListener(crate::CHANNEL, 0, &back) }.map(drop)
    }
    fn Connected(&self) -> Result<()> {
        Ok(())
    }
    fn Disconnected(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn Terminated(&self) -> Result<()> {
        Ok(())
    }
}

#[implement(IWTSListenerCallback)]
struct Listener;

impl IWTSListenerCallback_Impl for Listener_Impl {
    fn OnNewChannelConnection(&self, ch: Ref<IWTSVirtualChannel>, _: &BSTR, accept: *mut BOOL, out: OutRef<IWTSVirtualChannelCallback>) -> Result<()> {
        if accept.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *accept = false.into() };
        // Помощник не запущен: агенту отказываем, он попробует ещё раз.
        let Some(c) = pipe_name().and_then(|n| Cable::connect(&n).ok()) else { return Ok(()) };
        let line = Line::start(Arc::new(c), Remote(ch.ok()?.clone())).ok_or(E_UNEXPECTED)?;
        out.write(Some(line.into()))?;
        unsafe { *accept = true.into() };
        Ok(())
    }
}

/// Канал RDP. Писать в него можно из любого потока.
struct Remote(IWTSVirtualChannel);
unsafe impl Send for Remote {}

impl Remote {
    fn write(&self, b: &[u8]) -> bool {
        unsafe { self.0.Write(b, None) }.is_ok()
    }
    fn close(&self) {
        let _ = unsafe { self.0.Close() };
    }
}

#[implement(IWTSVirtualChannelCallback)]
struct Line {
    pipe: Arc<Cable>,
    out: Sender<Vec<u8>>,
    waiting: Arc<AtomicUsize>,
}

impl Line {
    fn start(pipe: Arc<Cable>, remote: Remote) -> Option<Self> {
        let (out, rx) = channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let (p, w) = (pipe.clone(), waiting.clone());
        // Поток клиента RDP рисует экран, ждать помощника он не должен.
        std::thread::Builder::new().spawn(move || {
            for b in rx {
                w.fetch_sub(b.len(), SeqCst);
                if p.write(&b).is_err() {
                    break;
                }
            }
            p.close();
        }).ok()?;
        let p = pipe.clone();
        std::thread::Builder::new().spawn(move || {
            while let Ok(b) = p.read() {
                if !remote.write(&b) {
                    break;
                }
            }
            p.close();
            remote.close();
        }).ok()?;
        Some(Self { pipe, out, waiting })
    }
}

impl IWTSVirtualChannelCallback_Impl for Line_Impl {
    fn OnDataReceived(&self, n: u32, b: *const u8) -> Result<()> {
        if b.is_null() || n == 0 {
            return Ok(());
        }
        let n = n as usize;
        if self.waiting.fetch_add(n, SeqCst) + n > QUEUE {
            self.pipe.close();
            return Ok(());
        }
        let _ = self.out.send(unsafe { std::slice::from_raw_parts(b, n) }.to_vec());
        Ok(())
    }
    fn OnClose(&self) -> Result<()> {
        self.pipe.close();
        Ok(())
    }
}

/// Вход в DLL. Вызывается дважды: сначала спрашивают, сколько модулей, потом берут их.
///
/// # Safety
/// Указатели даёт клиент RDP.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn VirtualChannelGetInstance(iid: *const GUID, count: *mut u32, out: *mut *mut c_void) -> HRESULT {
    if iid.is_null() || count.is_null() {
        return E_POINTER;
    }
    unsafe {
        if out.is_null() {
            *count = 1;
            return HRESULT(0);
        }
        if *count < 1 {
            return E_UNEXPECTED;
        }
        *count = 1;
        // Потоки канала могут пережить отключение, поэтому DLL остаётся в памяти до конца программы.
        let here = PCWSTR(VirtualChannelGetInstance as *const () as *const u16);
        let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, here, &mut HMODULE::default());
        let p: IWTSPlugin = Plugin.into();
        p.query(iid, out)
    }
}
