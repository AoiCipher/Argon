# Cara pakai Argon

Selamat datang! Panduan ini bakal nuntun kamu dari pertama buka aplikasi sampai
model yang ngikutin wajah kamu. Panduannya ngikutin tab di jendela setting, jadi
kamu bisa jalanin satu langkah demi satu.

## 1. Pertama kali buka

Buka Argon sekali. Dia bakal bikin folder `assets/` di sebelah program, dengan
folder `model/` di dalamnya.

```text
assets/
  model/
```

Folder `model/` isinya file face tracking. Kalau kamu install dari release, file
itu udah include, jadi nggak perlu download apa-apa. Kalau folder `mediapipe/`
nggak ada, coba ekstrak ulang rilisnya.

Argon nyimpen setting kamu di `settings.toml`. Buat buka folder-nya, pergi ke
**App settings > Advanced > Settings** lalu klik **Open file location**.

## 2. Tambahin model kamu

Taruh model Live2D kamu di folder sendiri di dalam `assets/character/`:

```text
assets/
  character/
    my-model/
      my.model3.json
      my.moc3
      texture_00.png
```

Setiap folder karakter harus punya tepat satu file `.model3.json`. Nama file-nya
bebas, dan nama folder pakai spasi juga boleh.

Buka Argon lagi, atau buka tab **Model**. Model kamu bakal muncul sebagai kartu di
daftar.

## 3. Render model kamu

1. Buka tab **Model**.
2. Klik kartu model kamu. Bordernya nyala kalau udah kepilih.
3. Klik **Render model**. Tombolnya abu-abu sampai kamu milih kartu.

Tips: **Show model folder** buka `assets/character/` di file manager kamu.
Klik **Render model** lagi di model yang lagi tampil buat mematikannya.

## 4. Nyalain kamera

1. Buka tab **Camera**.
2. Buka dropdown kamera lalu pilih kamera kamu.
3. Klik **Start camera**.
4. Centang **Preview** kalau kamu mau lihat gambar kamera beserta titik tracking-nya.

Kalau kamera kamu nggak ada di daftar, klik **Rescan**. Kalau tetap nggak muncul,
laporin sebagai bug ya. Kami lebih seneng dengar langsung.

Kalau kamu mau kamera otomatis nyala waktu Argon dibuka, centang **Start camera
automatically when Argon opens**.

## Setting model

Tab **Model settings** punya dua bagian.

**Background** buat milih gambar atau video background buat model. Klik
**Choose background** buat milih, **Clear background** buat hapus, dan
**Reset view** buat balikin model ke posisi default.

**Expressions** nampilin semua expression yang ditemuin Argon di model kamu. Pakai
kotak pencarian buat nyari satu expression.

- Setiap expression punya tombol kunci, misalnya `Q (focus only)`. Klik tombolnya
  lalu tekan tombol keyboard buat ngebind expression itu. Tombol yang kamu set
  bakal muncul di situ.
- Klik **Try** buat nyalain expression. Border barisnya nyala selama expression
  aktif. Klik **Try** lagi buat matiin.
- **Clear all expressions** mematikan semua expression yang aktif.
- **Ctrl+Shift+Delete** adalah tombol default untuk aksi clear yang sama. Kamu bisa
  ganti lewat tombol **Set keybind** di sebelah **Clear all expressions**.

Tombol huruf atau angka biasa cuma jalan kalau Argon lagi fokus. Di Windows, tombol
dengan modifier juga bisa jadi hotkey global waktu aplikasi lain yang fokus.

## App settings

Tab **App settings** punya lima bagian.

**Face tracking**

- **Face tracking runs on**: pilih **Auto**, **CPU**, atau GPU. Auto biasanya
  pilihan terbaik. GPU lebih cepat, dan CPU jalan di semua komputer. Perubahan
  langsung terasa.
- **Model**: model face tracking yang lagi dipakai. Klik **Rescan** setelah kamu
  nambahin file `.onnx` baru di `assets/model/`.
- **Movement smoothing**: **Low** paling cepat bereaksi. Setting lebih tinggi
  lebih stabil tapi reaksinya sedikit telat.

**Performance**

- **Performance mode**: **Battery saver** hemat daya, **Balanced** di tengah, dan
  **Smooth** paling bagus tampilannya tapi paling berat.
- **Warn when FPS drops below**: kalau FPS turun di bawah angka ini, counter FPS
  berkedip merah. Default-nya 24.

**Effects**

- **Auto blink**: model kedip sendiri waktu kamu nggak kedip, dan juga waktu
  kedip terdeteksi.
- **Blink detection**: pilih seberapa sensitif deteksi kedipnya.
- **Recenter**: baca ulang posisi wajah kamu dari kamera. Pakai ini kalau model
  nggak ngelihat lurus ke depan.

**Display**

- **Show FPS**: nampilin frame rate di preview.
- **Highlight low FPS**: bikin counter FPS berkedip merah kalau turunnya kelewatan.
- **Max texture size**: makin tinggi makin detail waktu zoom, tapi makin banyak
  memori yang kepakai. Pakai Low di PC yang lemah. Setting ini berlaku pas model
  di-load berikutnya.

**Advanced**

- **Settings** dan **Assets**: buka folder tempat Argon nyimpen setting dan aset kamu.
- **Verbose logs**: nyalain log detail. Berlaku pas Argon dibuka lagi.
- **Restore defaults**: reset semua setting, pilihan tersimpan, dan key expression.
  Klik sekali, lalu klik **Confirm restore** buat nyelesaiin. Ini nggak bisa
  dibatalin.

## Siap dipakai

Load model kamu, nyalain kamera, dan kasih waktu sebentar buat nemuin wajah kamu.
Model harusnya ngikutin gerakan kamu. Kalau ada yang nggak beres, daftar
[known issues](Known-Issue.id.md) adalah tempat pertama buat dicek.
