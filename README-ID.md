<div align="center">

<img src="assets/logo.png" width="96" alt="Logo Argon" />

# Argon

**Model Live2D kamu, ngikutin wajah kamu.**

Argon itu aplikasi kecil dan gratis buat VTuber. Dia buka model Live2D punya kamu di jendela, terus pakai webcam buat ngelacak wajah kamu, jadi modelnya ikut gerak kepala, mata, alis, dan mulut. Tujuan kami sih bikin aplikasinya tetap ringan, supaya bisa jalan barengan sama streaming kamu.

[Kenapa Argon](#kenapa-argon) · [Mulai cepat](#mulai-cepat) · [Unduh](#unduh) · [Memilih backend](#memilih-backend) · [Build dari source](#build-dari-source) · [Dokumentasi](#dokumentasi)

</div>

---

> **Baru pertama kali?** Selamat datang! Cara paling gampang buat mulai adalah lewat [panduan cara pakai](docs/Walktrough-ID.md). Di situ dijelasin langkah demi langkah, dari pertama buka aplikasi sampai modelnya gerak.

## Kenapa Argon

Laptop kentang nggak boleh jadi penghalang buat kamu bikin karier di dunia hiburan. Argon pengen jadi aplikasi yang ramah dan siap pakai, bahkan di laptop spek rendah: satu jendela, satu kamera, dan model Live2D kamu sendiri.

Aplikasinya masih baru, jadi masih ada beberapa hal yang error. Daftar [known issues](docs/Known-Issue.md)(ENG-ONLY!) jujur soal itu. Intinya, kami pengen setup-nya singkat, aplikasinya cukup ringan buat jalan bareng siaran, dan kamu bisa tampil di layar tanpa harus beli hardware baru dulu.

## Mulai cepat

1. Buka Argon sekali. Nanti dia bikin folder `assets/` di sebelah program.
2. Taruh model Live2D kamu di folder sendiri di dalam `assets/character/`. Di folder itu harus ada tepat satu file `.model3.json`, nama folder bebas.
3. Buka tab **Model**, klik model kamu, lalu pencet **Render model**.
4. Buka tab **Camera**, pilih kamera kamu, lalu pencet **Start camera**. Kalau kameranya nggak muncul, pencet **Rescan**.

Buat panduan lengkapnya, baca [Cara pakai Argon](docs/Walktrough-ID.md).

## Unduh

Unduh versi terbaru dari [halaman releases](https://github.com/AoiCipher/Argon/releases).

Pilih arsip yang cocok sama komputer dan kartu grafis kamu:

| Komputer kamu                               | Pilih                                       |
| ------------------------------------------- | ------------------------------------------- |
| Windows dengan kartu NVIDIA                 | build CUDA Windows (`cuda-windows`)         |
| Windows dengan AMD, Intel, atau tanpa kartu | build DirectML Windows (`directml-windows`) |
| Linux dengan kartu NVIDIA                   | build CUDA Linux (`cuda-linux`)             |
| Linux dengan AMD, Intel, atau tanpa kartu   | build CPU Linux (`cpu-linux`)               |
| macOS dengan Apple Silicon                  | build CoreML macOS (`coreml-macos-aarch64`) |

Build macOS cuma buat Apple Silicon ya. Nggak ada build buat Mac Intel.

Kalau kamu masih bingung, pilih DirectML di Windows, CPU di Linux, atau build CoreML di Mac Apple Silicon. Argon bisa otomatis balik ke CPU kalau opsi GPU nggak bisa jalan.

1. Unduh arsipnya dan ekstrak.
2. Di Windows dan Linux, pastiin folder `assets/` ada di sebelah program. Di macOS, `assets/` sudah ada di dalam app bundle.
3. Jalanin `Argon.exe` di Windows, `Argon` di Linux, atau buka `Argon.app` di macOS.

Rilisnya sudah include file face tracking, jadi kamu nggak perlu download apa-apa lagi buat mulai. Tapi karakternya nggak ikut, jadi lihat [Bawa model sendiri](#bawa-model-sendiri).

Kalau nggak ada build buat sistem kamu, silakan build dari source di bawah.

## Memilih backend

Tabel download di atas nentuin build apa yang tersedia. Setting ini nentuin build mana yang dipakai Argon.

Buka **App settings** dan cari **Face tracking runs on**.

| Pilihan  | Apa yang dilakukan                                                                  | Kapan pilih                                             |
| -------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------- |
| **Auto** | Nyoba GPU yang bisa jalan, kalau gagal balik ke CPU.                                | Mulai dari sini aja.                                    |
| **CPU**  | Jalan di prosesor. Pasti bisa di semua komputer.                                    | Kalau GPU nggak ada, nggak didukung, atau nggak stabil. |
| **GPU**  | Jalan di satu kartu grafis. Di Windows bisa DirectML atau CUDA. Di Linux cuma CUDA. | Kamu pengen tracking lebih cepat dan kartunya didukung. |

Di macOS, dropdown-nya cuma ada Auto dan CPU. Auto bakal pakai CoreML kalau bisa. Build macOS yang sudah jadi itu buat Apple Silicon.

Perubahan langsung terasa. Argon jalanin kedua model wajah pakai backend yang kamu pilih, terus ngecek apakah beneran kerja. Kalau nggak, Argon pindah ke opsi berikutnya yang bisa jalan, dan tulisan di bawah dropdown bakal nunjukin backend yang beneran aktif.

Mulai aja dari Auto. Kalau opsi GPU patah-patah atau error, pilih CPU. Kalau CPU terlalu lambat dan kamu punya kartu yang didukung, coba opsi GPU dari kartu itu.

Mau lihat daftar kartu grafis kamu? Jalanin `Argon --list-gpus` di terminal. Nanti keluar index GPU dan provider yang bisa dipakai tiap kartu.

## Build dari source

Kamu butuh [Rust](https://rustup.rs) dan [Git](https://git-scm.com).

- **Windows:** install MSVC build tools dari Visual Studio.
- **Linux:** install paket development X11, Wayland, dan Vulkan. Workflow rilis pakai `libx11-dev libxcursor-dev libxinerama-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev libvulkan1 mesa-vulkan-drivers`.

Build pertama bakal makan waktu beberapa menit, jadi sekalian ngemil dulu aja.

```sh
git clone https://github.com/AoiCipher/Argon
cd Argon
cargo run
```

Buat build rilis, pakai `cargo build --release`. Programnya ada di `target/release/`.

Clone baru nggak include file face tracking. Download dulu ke `assets/model/mediapipe/`:

- [face_detection_short_range.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_detection_short_range.onnx)
- [face_landmarker_Nx3x256x256.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_landmarker_Nx3x256x256.onnx)

## Bawa model sendiri

Argon nggak nyediain karakter, soalnya model Live2D biasanya punya lisensi dari pembuatnya. Tolong ikutin lisensi yang datang bareng model kamu, dan biarkan folder model tetap di tempatnya selama Argon jalan.

Kalau kamu mau pakai model face tracking sendiri, Argon nerima pasangan detector dan landmarker apa pun yang sesuai sama [spesifikasi model](docs/Model-Specification.md). Taruh folder model wajahnya di `assets/model/`, terus pilih dari dropdown Model di App settings.

## Ada yang nggak jalan?

Tenang, sebagian besar masalah gampang kok dibenerin.

- **Model kamu nggak muncul:** cek folder di `assets/character/` apakah cuma ada tepat satu file `.model3.json`. [Panduan cara pakai](docs/Walktrough.md) nunjukin susunan foldernya.
- **Kamera nggak muncul:** pencet **Rescan** di tab Camera. [Panduan cara pakai](docs/Walktrough.md) juga bahas langkah kamera. Kalau masih nggak muncul, tolong laporin sebagai bug.
- **Tracking nggak mulai:** cek model wajah di App settings, dan lihat [spesifikasi model](docs/Model-Specification.md) buat tau apa aja yang diterima Argon.
- **Tracking terasa lambat atau GPU gagal:** coba CPU atau GPU lain. Lihat [Memilih backend](#memilih-backend).
- **Masalah yang diketahui:** lihat [Known issues](docs/Known-Issue.md) buat daftar yang lagi kami kerjain.

## Dokumentasi

- [Cara pakai Argon](docs/Walktrough.md): panduan lengkap, langkah demi langkah.
- [Spesifikasi model](docs/Model-Specification.md): model face tracking apa aja yang diterima Argon.
- [Known issues](docs/Known-Issue.md): hal-hal yang kami tau belum jalan.

## Kredit

- [Ayagami](https://github.com/AyagamiDev/ayagami) buat load dan render model Live2D.
- `ort` dan ONNX Runtime buat jalanin model face tracking.
- Model deteksi dan landmark wajah dari [konversi ONNX MediaPipe punya yakhyo](https://github.com/yakhyo/mediapipe-face-mesh-onnx).

## Lisensi

Argon dilisensiin ganda di bawah Apache-2.0 dan MIT. Lihat `LICENSE-APACHE` dan `LICENSE-MIT`. Pilih yang paling cocok buat kamu.
