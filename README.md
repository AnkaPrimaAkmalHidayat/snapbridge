# SnapBridge

Kirim foto atau teks dari browser HP ke Windows lewat jaringan lokal. Rust menangani sesi, kompresi gambar dan clipboard. Semua halaman dan aset antarmuka disertakan dalam executable.

![Kotak masuk di PC dengan contoh kiriman](previews/desktop.png)

## Mulai di Windows 10 atau 11 x64

1. Jalankan **SnapBridge.exe**. Panel penerima terbuka di browser default PC. Hubungkan PC dan HP ke jaringan lokal tepercaya yang sama.
2. Klik **Buat kode QR**. Bila ada beberapa koneksi jaringan, periksa bagian **Alamat IPv4 PC** dan gunakan IPv4 privat pada adaptor yang terhubung ke HP.
3. Pindai QR dengan kamera HP. Buka tautannya di browser. QR berlaku 2 menit untuk satu perangkat. Setelah terhubung, sesi berlangsung 15 menit.
4. Gunakan tab **Foto** atau **Teks**, lalu tekan **Kirim**. Kompresi opsional dilakukan di PC setelah transfer.
5. Di PC, klik gambar kecil atau **Aa** untuk melihat isinya. Klik **Salin** lalu tekan **Ctrl + V** di aplikasi tujuan, atau klik **Simpan** untuk mengunduh file. Jika tujuan tidak menerima gambar dari clipboard, gunakan file hasil unduhan.
6. Untuk menyalin foto berikutnya secara otomatis, centang **Salin otomatis foto baru** setelah HP terhubung. Foto baru akan menimpa isi clipboard. Teks selalu memerlukan tindakan manual. Bila clipboard sibuk, gunakan **Salin** lagi.
7. Klik **Putuskan sesi** untuk menghentikan penerimaan dari HP. **Keluar** menghentikan aplikasi dan menghapus kotak masuk. Jika semua tab penerima ditutup, proses berhenti setelah kira-kira tiga menit tanpa permintaan dari panel PC.

[Contoh layar HP](previews/phone.png)

## Batas penggunaan

- Gunakan hanya pada jaringan tepercaya. Transfer HTTP lokal ini **tidak terenkripsi**. QR memberi akses mengirim kepada pemindai pertama. Jangan bagikan QR, tautan panel, kata sandi atau dokumen sensitif.
- Penerima PC hanya tersedia pada loopback. Listener HP dibuka setelah permintaan QR, pada satu alamat IPv4 privat. Tidak ada akun atau layanan cloud. Browser dapat menyimpan jejak aktivitas. Menghapus kiriman tidak menghapus unduhan maupun riwayat clipboard Windows.
- JPEG, PNG dan WebP hingga 24 MiB, 32 megapiksel dan 12.000 piksel per sisi. Jika kamera menggunakan HEIC, pilih JPEG atau ekspor foto terlebih dahulu.
- Mode **Asli** menyimpan byte lengkap termasuk metadata foto. Pilihan 100, 200, 500 dan 1.000 KB menghasilkan JPEG baru dengan latar putih untuk bagian transparan. Ukuran piksel dapat berkurang. Satu KB sama dengan 1.000 byte.
- Teks maksimal 64 KiB. Kotak masuk sementara menampung maksimal 8 item atau 64 MiB selama 30 menit. Item terlama keluar lebih dulu.

## Jika HP tidak tersambung

Pastikan alamat IPv4 milik PC pada jaringan yang sama. Jaringan tamu dan beberapa hotspot membatasi komunikasi antarperangkat. Periksa izin jaringan privat untuk aplikasi ini jika Windows meminta. Pertahankan perlindungan firewall. Jika pemindai menampilkan halaman pratinjau yang mengambil sesi lebih dulu, buat QR baru lalu gunakan kamera bawaan HP.

## Build dan tes

Gunakan Rust stable beserta target Windows x64 dan linker yang sesuai. Jalankan dari root proyek. Python 3.9+ diperlukan untuk tes integrasi.

```powershell
cargo build --release --locked
cargo test --release --locked
python -B tests/smoke.py target/release/snapbridge.exe
```

Mode `--test-local` mencetak tautan sementara khusus pengujian, memakai dua listener loopback dan menonaktifkan penulisan clipboard. Jangan bagikan log sesi aktif. Pengujian mencakup klaim QR, batas akses pengirim dan penerima, pemutusan sesi, transfer, kompresi, dan penghapusan.

Lisensi MIT. Lihat [pemberitahuan dependensi](THIRD-PARTY.txt).
