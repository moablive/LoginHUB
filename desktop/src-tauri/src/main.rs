// Sem janela de terminal extra no Windows em release; no Mac e no Android não muda nada.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    loginhub_desktop_lib::run();
}
