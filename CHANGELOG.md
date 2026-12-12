# Log Update Fitur - Kromabay

Catatan resmi perkembangan fitur **Kromabay** (Linux & Windows GPU-Accelerated Color Grading Studio). Dokumen ini diperbarui setiap kali fitur baru ditambahkan atau antarmuka disempurnakan.

---

## [0.3.0] - Custom Tone Curves (Y / R / G / B) & Live Vectorscope

### Rebrand Proyek
- Mengganti nama proyek, binary, paket Cargo, installer, dan identitas aplikasi menjadi **Kromabay** (`kromabay`) agar unik dan bebas bentrok merek di ekosistem color grading.

### Engine Color Grading 16-bit GPU & CPU
- **Custom Tone Curves 4-Channel (`Y Master`, `Red`, `Green`, `Blue`)**:
  - Menambahkan `CurveChannel` (spline kubik Hermite monoton Fritsch-Carlson hingga 12 titik kontrol tanpa *overshoot*, stack-allocated & kompatibel mundur dengan preset JSON lama via `#[serde(default)]`) dan `ToneCurves` ke `GradeParams`.
  - Evaluasi GPU WGSL (`src/gpu/shader.wgsl`) menggunakan 1D LUT 256-entri 32-bit float (`curve_lut: array<vec4<f32>, 256>`, `FLAG_CURVES`) dengan interpolasi linear yang identik dengan referensi CPU (`apply_grade_cpu`), diverifikasi penuh oleh unit test GPU headless (`wgsl_gpu_pipeline_matches_cpu_reference`).
- **Preset Film Baru (`Kodak 2383 Matte`)**:
  - Menambahkan preset sinematik **`Kodak 2383 Matte`** di Gallery yang menggabungkan film-matte Tone Curves (Y/R/B) dengan Color Wheels.
- **Headless GPU Batch CLI (`kromabay batch`)**:
  - Menambahkan `HeadlessGpuGrader` (`src/gpu/mod.rs`) dan subcommand `kromabay batch --input <file|dir> --output <dir> --preset <preset.json|name> [--format jpg|png]` untuk color grading massal resolusi penuh langsung di GPU WGSL 16-bit tanpa membuka jendela GUI (dengan fallback CPU otomatis).
- **Engine Live Vectorscope BT.709**:
  - Menambahkan `VectorscopeData` dan proyeksi `srgb_to_bt709_uv` di `compute_scopes` yang menghitung Histogram, RGB Parade, dan Vectorscope secara bersamaan dalam satu pass cepat.

### Antarmuka Color Page & Scopes
- **Tab `Curves` di Lower Console**:
  - Editor kurva interaktif dengan siluet Histogram live di belakang grid 4x4, garis *ghost* channel lain yang aktif, klik untuk tambah titik, drag (`Shift + drag` presisi halus 0.25x), klik kanan / double-click untuk hapus atau reset titik ujung, indikator koordinat monospace `In -> Out`, 4 bentuk cepat (`Linear`, `Soft S`, `Film matte`, `Punch S`), serta tombol `Reset ch` dan `Reset curves`.
- **Tab `Vector` (BT.709 Vectorscope) di Panel Scopes**:
  - Vectorscope melingkar terkalibrasi (ring 100%, 75%, 25%), **Skin Tone Line** (garis I 123 derajat), 6 kotak target SMPTE 75% (`R`, `Mg`, `B`, `Cy`, `G`, `Yl`), dan phosphor scatter berwarna real-time.
- **Serial Node Graph 5-Node**:
  - Memperluas rantai node serial menjadi `01 White balance -> 02 Tone & light -> 03 Color wheels -> 04 Color & presence -> 05 Tone curves` lengkap dengan bypass GPU independen (`Ctrl+D` atau klik badge `05`) dan perpindahan tab otomatis saat node diklik.

---

## [0.2.0] - Color Wheels (Lift / Gamma / Gain / Offset)

### Engine Color Grading 16-bit GPU & CPU
- **4-Way Primaries Color Wheels (`Lift`, `Gamma`, `Gain`, `Offset`)**:
  - Menambahkan `ColorWheel { x, y, luma }` ke `GradeParams` (serta kompatibilitas mundur preset JSON lama via `#[serde(default)]`) dan memperluas `GradeUniforms` GPU WGSL menjadi 128 byte teralign.
  - Pemetaan vektor krominans 2D `wheel_xy_to_rgb_delta` yang menjaga luminans Rec. 709 tetap netral saat menggeser warna, ditambah kontrol Master Luminance (`Y`) per roda:
    - **Lift**: menggeser shadow dengan titik tumpu di white (`1.0`).
    - **Gamma**: kurva pangkat midtone yang menjaga black (`0.0`) dan white (`1.0`).
    - **Gain**: pengali highlight dengan titik tumpu di black (`0.0`).
    - **Offset**: pergeseran linear global gaya *printer lights*.
  - Paritas presisi 100% antara shader GPU WGSL (`src/gpu/shader.wgsl`) dan referensi CPU (`apply_grade_cpu`), diverifikasi otomatis lewat unit test GPU headless.
- **Preset Bawaan Baru**:
  - Menambahkan preset sinematik **`Teal & Orange`** di Gallery yang memanfaatkan langsung kombinasi Lift, Gamma, dan Gain Color Wheels.

### Antarmuka Color Page & Node Graph
- **Tab `Color wheels` di Lower Console**:
  - Empat roda warna sejajar (`Lift | Gamma | Gain | Offset`) dengan cincin spektrum studio terkalibrasi, crosshair & cincin 50%, trackball drag halus (`Shift + drag` untuk presisi 0.25x, double-click untuk reset chroma), Master Luminance Wheel horizontal bergerigi, pembacaan angka monospace `Y / R / G / B`, tombol reset per roda, dan tombol **Reset wheels**.
  - Terintegrasi penuh dengan **Undo/Redo** (`Ctrl+Z` / `Ctrl+Shift+Z`), **Grade history**, **Grab still**, dan ekspor/impor preset JSON.
- **Serial Node Graph 4-Node**:
  - Memperbarui rantai node serial di panel kanan menjadi `01 White balance -> 02 Tone & light -> 03 Color wheels -> 04 Color & presence` dengan toggle bypass independen langsung di GPU (`Ctrl+D` atau klik nomor `03`) dan perpindahan tab konsol otomatis saat node diklik.

---

## [0.1.2] - Performa Non-Blocking Import/Export & Pembersihan Title

### Performa (Fix FPS Drop di Linux & Windows)
- **Background Import Thread (`start_import_path`)**:
  - Decoding gambar (PNG, JPEG, TIFF, WebP, BMP termasuk 16-bit), konversi 16-bit linear, dan downsampling grid scope kini berjalan di worker thread terpisah saat drag & drop, File > Import, maupun argumen CLI sehingga UI tetap mulus tanpa drop FPS.
- **Background GPU Export Thread (`GpuExportJob`)**:
  - Render GPU offscreen (`render_rgba8`), buffer readback, dan kompresi file (`save_rgba8_image`) kini dijalankan sepenuhnya di worker thread menggunakan cloned `wgpu` handles tanpa menahan write lock `egui_wgpu` renderer.
  - Optimasi kompresi PNG lossless dengan `CompressionType::Fast` + `FilterType::Adaptive` (3-5x lebih cepat) serta penghapusan salinan buffer RGBA ekstra.
  - Indikator spinner ringan di status bar dan status `Exporting...` pada tombol Export selama proses berjalan.

### Pembersihan Copy & Title
- Menghapus seluruh em-dash pada title window utama (`Kromabay`), judul dialog native (`Import Media`, `Export Graded Image`), dan teks status.

---

## [0.1.1] - Poles Antarmuka Color Page (`unslop`)

### Antarmuka & Craft Visual
- **Ikon Garis Vektor Kustom (Nol Emoji)**:
  - Mengganti seluruh emoji dan simbol Unicode di dock, toolbar Viewer, konsol Primaries, top bar, dan handle Image Wipe dengan set ikon vektor kustom `UiIcon` (`1.5px` stroke seragam via `egui::Painter`: Undo, Redo, Reset, Folder, Sliders, Export, Camera, SplitWipe, Eyedropper, Power, SplitArrows).
- **Palet Graphite Dark Netral Murni & Aksen Tunggal**:
  - Menyelaraskan semua permukaan panel ke ramp **Graphite Dark** tanpa *color cast* (`#0F0F10` -> `#141415` -> `#19191B` -> `#1D1D20` -> `#232325`) dengan hairline 8% dan highlight bevel atas 1px agar persepsi warna saat grading tetap akurat.
  - Memfokuskan aksen visual pada satu warna **Studio Amber (`#E8963A`)** di seluruh workspace (termasuk tab aktif `Color` di bottom dock), menghapus strip warna dekoratif pada kartu Node Graph, dan membatasi warna semantik hijau/merah hanya pada status sinyal & Bypass.
- **Ritme Spasi Skala 4px & Radius Bertingkat**:
  - Menyelaraskan padding panel, tinggi baris, ukuran tombol (`24px`), dot-grid Node Graph (`16px`), jarak kartu (`4px`/`8px`), dan radius bertingkat (`4px` kontrol/badge, `6px` kartu/bay/well, `8px` jendela modal).
- **Tipografi, Copy & Detail Instrumen Kalibrasi**:
  - Mengubah seluruh header panel, tab, badge, dan status dari ALL-CAPS ke **sentence case** yang tenang dan ringkas tanpa titik akhir.
  - Merapikan menu dropdown (`menu_action` / `menu_toggle`) dengan shortcut monospace rata kanan, menambahkan keycap chip pada modal **Keyboard shortcuts**, serta menggunakan font monospace untuk seluruh angka slider, pembacaan piksel, dan info clip.
  - Menambahkan **penanda titik nol (`0`) presisi 1px** pada track slider Primaries sebagai detail kalibrasi khas Kromabay.

---

## [0.1.0] - Rilis Fondasi & DaVinci Resolve Color Page

### Engine Color Grading & Pipeline GPU
- **16-bit Linear Float GPU Pipeline (`wgpu` + WGSL)**:
  - Pemrosesan warna real-time langsung di GPU dengan tekstur `Rgba16Float` (linear light) agar gradasi tonal halus tanpa *banding*.
  - Full-resolution GPU offscreen export yang identik dengan pratinjau Viewer.
  - Verifikasi paritas otomatis GPU vs CPU (`wgsl_gpu_pipeline_matches_cpu_reference`, 10/10 unit test lolos).
- **10 Parameter Basic Adjustments**:
  - **White Balance**: `Temperature`, `Tint`.
  - **Tone & Light**: `Exposure` (EV), `Contrast`, `Highlights`, `Shadows`, `Whites`, `Blacks`.
  - **Color & Presence**: `Vibrance`, `Saturation`.
- **Arsitektur Media Siap Video**:
  - Trait abstrak `MediaSource` + struktur `Frame` (`StillImageSource` untuk gambar diam PNG, JPEG, TIFF, WebP, BMP termasuk 16-bit, siap dikembangkan ke decoding video di rilis mendatang).
  - Generator bawaan *Reference Chart* (1280x800 lanskap + 12 patch warna) saat aplikasi pertama kali dibuka.

### Antarmuka Gaya DaVinci Resolve Color Page
- **Color Viewer (Tengah)**:
  - Zoom halus mengikuti kursor (scroll), pan (drag), Fit (`0` / `Shift+Z`), 100% (`1`), dan double-click toggle Fit/100%.
  - **Image Wipe** (`Ctrl+W`): garis geser interaktif Before/After langsung di atas gambar.
  - **Global Bypass** (`Shift+D` atau tahan `\`) untuk perbandingan cepat ke gambar asli.
  - **RGB / Luma Pixel Picker**: membaca nilai RGB, Hex, Luma (%), dan koordinat piksel secara langsung.
  - Drag & drop gambar atau file preset `.json` langsung ke Viewer.
- **Serial Node Graph Interaktif (Kanan Atas)**:
  - Rantai 3 node serial (`01 White balancebalance` -> `02 Tone & lightlight` -> `03 Color & presencepresence`).
  - Klik badan node untuk memilih; klik nomor node atau tekan `Ctrl+D` untuk Bypass/Aktifkan node secara live di GPU.
- **Live Video Scopes (Kanan Bawah)**:
  - **RGB Parade** 10-bit (skala graticule `0-1023`) yang diperbarui real-time.
  - **RGB + Luminance Histogram**.
  - **Clip infoinfo** (nama file, jenis media, resolusi & megapixel, pipeline kedalaman bit, dan hasil Pixel Probe).
- **Primaries Console & Grade History (Bawah)**:
  - 3-bay horizontal Primaries Deck agar 10 slider terlihat bersamaan, lengkap dengan input numerik presisi, double-click reset, dan tombol reset per parameter.
  - **Undo / Redo** (`Ctrl+Z` / `Ctrl+Y`) dan panel **Grade historyhistory** interaktif (hingga 100 langkah) untuk melompat ke titik perubahan mana pun.
- **Gallery Stills & Look Presets (Kiri Atas)**:
  - **Grab stillstill** (`Ctrl+G`) untuk menyimpan snapshot look sesi aktif dengan kartu pratinjau 5 swatch warna live.
  - Koleksi bawaan *Looks* siap pakai, serta **Import / Export Look (`.json`)**.
- **Workspace & Navigasi**:
  - Top bar menu lengkap (`File`, `Edit`, `Color`, `Workspace`, `Help`), toggle panel (`Gallery`, `Nodes`, `Scopes`), serta Bottom Page Switcher Dock (`Media | Color | Deliver`).
  - Modal **Keyboard shortcuts** dan **About Kromabay**.

### Branding, Ikon & Distribusi GitHub (Linux & Windows)
- **Identitas & Ikon Resmi Kromabay**:
  - Ikon prisma spektrum kustom dalam format PNG transparan (`512px`, `256px`, `128px`) dan multi-size Windows `.ico` yang tertanam langsung ke binary via `build.rs` & window icon.
- **Installer Sekali Perintah dari GitHub & Launcher Ikon**:
  - Linux: `install.sh` / `uninstall.sh` + desktop entry (`kromabay.desktop`) sehingga muncul di menu aplikasi dan bisa dijalankan dari ikon.
  - Windows: `install.ps1` / `uninstall.ps1` dengan instalasi shortcut Start Menu & Desktop otomatis.
- **GitHub Actions CI/CD**:
  - `ci.yml` untuk validasi build & test lintas platform (Linux & Windows).
  - `release.yml` untuk build rilis otomatis (`.tar.gz` Linux & `.zip` Windows) setiap tag versi dibuat.
