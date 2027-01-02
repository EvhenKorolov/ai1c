//! Поддельный клиент RDP для проверок: загружает настоящую DLL и вместо сети соединяет её
//! с агентом именованным каналом. Запуск: fake_rdp ПУТЬ_К_DLL ИМЯ_КАНАЛА_АГЕНТА
use ai1c_rdp::{Cable, listen};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::RemoteDesktop::*;
use windows::core::{BOOL, BSTR, GUID, HRESULT, HSTRING, Interface, PCSTR, Ref, Result, implement, s};

static LISTENER: Mutex<Option<Held>> = Mutex::new(None);
struct Held(IWTSListenerCallback);
unsafe impl Send for Held {}

#[implement(IWTSVirtualChannelManager)]
struct Manager;
impl IWTSVirtualChannelManager_Impl for Manager_Impl {
    fn CreateListener(&self, name: &PCSTR, _: u32, back: Ref<IWTSListenerCallback>) -> Result<IWTSListener> {
        assert_eq!(unsafe { name.to_string() }.unwrap(), "AI1C");
        *LISTENER.lock().unwrap() = Some(Held(back.ok()?.clone()));
        Ok(NoListener.into())
    }
}

#[implement(IWTSListener)]
struct NoListener;
impl IWTSListener_Impl for NoListener_Impl {
    fn GetConfiguration(&self) -> Result<windows::Win32::System::Com::StructuredStorage::IPropertyBag> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
}

#[implement(IWTSVirtualChannel)]
struct Net(Arc<Cable>);
impl IWTSVirtualChannel_Impl for Net_Impl {
    fn Write(&self, n: u32, b: *const u8, _: Ref<windows::core::IUnknown>) -> Result<()> {
        self.0.write(unsafe { std::slice::from_raw_parts(b, n as usize) }).map_err(|_| windows::Win32::Foundation::E_FAIL.into())
    }
    fn Close(&self) -> Result<()> {
        self.0.close();
        Ok(())
    }
}

type Entry = unsafe extern "system" fn(*const GUID, *mut u32, *mut *mut c_void) -> HRESULT;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let entry: Entry = unsafe { std::mem::transmute(GetProcAddress(LoadLibraryW(&HSTRING::from(&a[1])).expect("DLL не загрузилась"), s!("VirtualChannelGetInstance")).expect("в DLL нет входа")) };
    let mut n = 0;
    unsafe { entry(&IWTSPlugin::IID, &mut n, std::ptr::null_mut()) }.ok().unwrap();
    assert_eq!(n, 1);
    let mut p = std::ptr::null_mut();
    unsafe { entry(&IWTSPlugin::IID, &mut n, &mut p) }.ok().unwrap();
    let plugin = unsafe { IWTSPlugin::from_raw(p) };
    let manager: IWTSVirtualChannelManager = Manager.into();
    unsafe { plugin.Initialize(&manager) }.unwrap();
    println!("модуль загружен");
    listen(&a[2], |c| {
        let c = Arc::new(c);
        let ch: IWTSVirtualChannel = Net(c.clone()).into();
        let (mut ok, mut back) = (BOOL(0), None);
        unsafe { LISTENER.lock().unwrap().as_ref().unwrap().0.OnNewChannelConnection(&ch, &BSTR::new(), &mut ok, &mut back) }.unwrap();
        println!("подключение: {}", if ok.as_bool() { "принято" } else { "отказ, помощник не запущен" });
        let Some(back) = back.filter(|_| ok.as_bool()) else { return };
        // RDP отдаёт данные кусками, границы сообщений не совпадают с нашими.
        while let Ok(b) = c.read() {
            for part in b.chunks(1000) {
                unsafe { back.OnDataReceived(part) }.unwrap();
            }
        }
        unsafe { back.OnClose() }.unwrap();
        println!("отключение");
    })
    .unwrap();
}
