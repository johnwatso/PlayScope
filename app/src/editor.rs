//! Standard Windows dialogs give text fields IME, password masking, clipboard,
//! screen reader support and keyboard navigation without reimplementing editing.
use windows_sys::Win32::{
    Foundation::*,
    UI::{
        Controls::{EM_LIMITTEXT, EM_SETSEL},
        Input::KeyboardAndMouse::SetFocus,
        WindowsAndMessaging::*,
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Prompt<'a> {
    value: String,
    limit: usize,
    max: Option<u32>,
    choices: &'a [String],
    index: i32,
}

pub fn edit(title: &str, value: String, limit: usize, password: bool, max: Option<u32>) -> Option<String> {
    let mut p = Prompt { value, limit, max, choices: &[], index: -1 };
    p.run(title, password).then_some(p.value)
}

pub fn choose(title: &str, choices: &[String], index: i32) -> Option<i32> {
    if choices.is_empty() {
        return None;
    }
    let mut p = Prompt { value: String::new(), limit: 100, max: None, choices, index };
    p.run(title, false).then_some(p.index)
}

const INPUT: i32 = 100;
const LIST: i32 = 101;

impl Prompt<'_> {
    fn run(&mut self, title: &str, password: bool) -> bool {
        // Win32 standard DLGTEMPLATE and its items in dialog units, DWORD aligned.
        let list = !self.choices.is_empty();
        let h = if list { 186 } else { 68 };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_SETFONT as u32 | DS_CENTER as u32 | DS_MODALFRAME as u32;
        let mut d = vec![style as u16, (style >> 16) as u16, 0, 0, if list { 4 } else { 3 }, 0, 0, 294, h, 0, 0];
        d.extend(wide(title));
        d.push(10);
        d.extend(wide("Segoe UI"));
        let mut add = |class, id: i32, x, y, w, h, style, text: &str| {
            if d.len() % 2 != 0 {
                d.push(0)
            }
            let style = style | WS_CHILD | WS_VISIBLE | WS_TABSTOP;
            d.extend([style as u16, (style >> 16) as u16, 0, 0, x, y, w, h, id as u16, 0xffff, class]);
            d.extend(wide(text));
            d.push(0);
        };
        let extra = if password {
            ES_PASSWORD
        } else if self.max.is_some() {
            ES_NUMBER
        } else {
            0
        };
        add(0x81, INPUT, 10, 10, 274, 19, WS_BORDER | (ES_AUTOHSCROLL | extra) as u32, "");
        if list {
            add(
                0x83,
                LIST,
                10,
                34,
                274,
                116,
                WS_BORDER | WS_VSCROLL | WS_HSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
                "",
            );
        }
        add(0x80, IDOK, 170, h - 27, 54, 17, BS_DEFPUSHBUTTON as u32, "OK");
        add(0x80, IDCANCEL, 230, h - 27, 54, 17, 0u32, "Cancel");
        let mut template = vec![0u32; d.len().div_ceil(2)];
        unsafe {
            std::ptr::copy_nonoverlapping(d.as_ptr(), template.as_mut_ptr().cast(), d.len());
            let code = DialogBoxIndirectParamW(
                std::ptr::null_mut(),
                template.as_ptr().cast(),
                crate::win::owner(),
                Some(dialog),
                self as *mut _ as isize,
            );
            if code == -1 {
                crate::win::complain("Windows couldn't open the editor. No changes were made.");
            }
            code == IDOK as isize
        }
    }

    unsafe fn filter(&self, list: HWND, search: &str) {
        let term = search.to_lowercase();
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        let mut select = -1;
        for (i, v) in self.choices.iter().enumerate() {
            if !term.is_empty() && !v.to_lowercase().contains(&term) {
                continue;
            }
            let row = SendMessageW(list, LB_ADDSTRING, 0, wide(v).as_ptr() as isize);
            if row < 0 {
                continue;
            }
            SendMessageW(list, LB_SETITEMDATA, row as usize, i as isize);
            if i as i32 == self.index || select < 0 {
                select = row
            }
        }
        SendMessageW(list, LB_SETCURSEL, select as usize, 0);
        SendMessageW(list, LB_SETHORIZONTALEXTENT, 2400, 0);
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(list, std::ptr::null(), 1);
    }
}

unsafe fn text(w: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(w) as usize + 1];
    let len = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        let p = &*(l as *const Prompt);
        let input = GetDlgItem(hwnd, INPUT);
        SendMessageW(input, EM_LIMITTEXT, p.limit, 0);
        SetWindowTextW(input, wide(&p.value).as_ptr());
        SendMessageW(input, EM_SETSEL, 0, -1);
        if !p.choices.is_empty() {
            SendMessageW(input, 0x1501, 1, wide("Search…").as_ptr() as isize);
            p.filter(GetDlgItem(hwnd, LIST), "");
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, l);
        SetFocus(input);
        #[cfg(feature = "pictures")]
        PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        return 0;
    }
    if msg != WM_COMMAND {
        return 0;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Prompt;
    if ptr.is_null() {
        return 0;
    }
    let (id, event) = ((w & 0xffff) as i32, (w >> 16) as u32);
    if id == IDCANCEL {
        EndDialog(hwnd, 0);
        return 1;
    }
    let list = GetDlgItem(hwnd, LIST);
    let input = GetDlgItem(hwnd, INPUT);
    if id == INPUT && event == EN_CHANGE && !list.is_null() {
        (*ptr).filter(list, &text(input));
        return 1;
    }
    if id != IDOK && !(id == LIST && event == LBN_DBLCLK) {
        return 0;
    }
    if !list.is_null() {
        let row = SendMessageW(list, LB_GETCURSEL, 0, 0);
        if row < 0 {
            return 1;
        }
        let index = SendMessageW(list, LB_GETITEMDATA, row as usize, 0) as i32;
        if index < 0 || index as usize >= (&(*ptr).choices).len() {
            return 1;
        }
        (*ptr).index = index;
    } else {
        let value = text(input);
        if let Some(max) = (*ptr).max {
            if !value.parse::<u32>().is_ok_and(|n| n <= max) {
                MessageBoxW(
                    hwnd,
                    wide(&format!("Enter a whole number from 0 to {max}.")).as_ptr(),
                    wide("PlayScope").as_ptr(),
                    MB_ICONWARNING,
                );
                return 1;
            }
        }
        (*ptr).value = value;
    }
    EndDialog(hwnd, IDOK as isize);
    1
}
