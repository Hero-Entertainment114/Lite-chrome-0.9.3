mod adblock;
mod browser;
mod extensions;
mod launcher;
mod pages;
mod passwords;
mod storage;

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.iter().any(|a| a == "--launcher" || a == "-l") {
        let initial_url = args
            .iter()
            .skip(1)
            .find(|a| !a.starts_with('-'))
            .map(String::as_str);

        match launcher::launch_optimized_chrome(initial_url) {
            Ok(bin) => println!("Đã khởi chạy Chrome/Chromium chế độ tối ưu RAM từ: {bin}"),
            Err(err) => {
                eprintln!("Không thể khởi chạy Chrome tối ưu: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Err(err) = browser::run_browser() {
        eprintln!("Lỗi trình duyệt LiteChrome: {err}");
        std::process::exit(1);
    }
}
