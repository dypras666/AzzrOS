# amrbianos

Sistem operasi desktop kecil untuk ARM64. Kernelnya kernel Armbian yang sudah jadi; semua yang lain ditulis ulang dalam Rust.

| Bagian | Isi | Sumber |
|---|---|---|
| Bootloader | Program UEFI yang membuka kernel zstd | `crates/loader` |
| Kernel | Linux 6.18.70 dari `apt.armbian.com`, tidak diubah (bahasa C) | diunduh `build.sh` |
| Userland | Satu program statis: init, pemuat driver, DHCP/NTP, shell, 44 perintah | `crates/os` |
| Desktop | Compositor, dock, menu bar, pencarian, 7 aplikasi. Tanpa X11, Wayland, atau GTK | `crates/desktop` |
| Pembuat image | GPT, FAT, initrd | `crates/mkimage`, `crates/gptlite` |

`upstream/armbian-build` adalah klon framework build Armbian, hanya untuk rujukan. Build tidak memakainya.

## Menjalankan

```bash
./build.sh vm    # build/amrbianos-vm.img
./run.sh         # jalankan di QEMU; ./run.sh --reset untuk mulai dari disk kosong
```

Desktop mengikuti ukuran jendela QEMU, termasuk layar penuh. Setelah `./build.sh vm`, `./run.sh` memperbarui sistem di disk lama tanpa mengubah berkasmu.

Perlu `rustup`, dan `qemu` untuk `run.sh`.

| Tombol | Fungsi |
|---|---|
| ⌘ Spasi | Cari program dan berkas, atau berhitung |
| ⌘ Tab | Jendela berikutnya |
| ⌘ N / W / M / Q | Baru / tutup / minimalkan / keluar |
| ⌘ C / V / X / Z / S | Salin / tempel / potong / urungkan / simpan |

⌘ adalah tombol Super/Windows; Alt juga bisa. Seret jendela ke tepi kiri, kanan, atau atas untuk menempelkannya.

## Board ARM

`./build.sh sbc` menambahkan driver Rockchip, Allwinner, dan Amlogic. **Image ini belum pernah dicoba di board sungguhan.**
Board harus sudah punya firmware dengan dukungan UEFI, misalnya U-Boot di SPI flash. Image tidak berisi U-Boot; 16 MB pertama
dikosongkan (selain tabel partisi) untuk firmware board yang disimpan di kartu SD.

Boot pertama melebarkan partisi data sampai ujung disk lalu memformatnya. Itu hanya terjadi bila partisi `amr-data` masih kosong.

## Batasan

- Program Linux biasa (Firefox, LibreOffice, paket `apt`) tidak bisa dijalankan: tidak ada glibc, X11, Wayland, atau manajer paket.
- Belum ada Wi-Fi, suara, Bluetooth, akselerasi GPU, dan HTTPS. Jaringan hanya kabel, IPv4.
- Satu pengguna, root, tanpa kata sandi. Jangan dipakai untuk data penting atau di jaringan yang tidak dipercaya.
- Papan ketik hanya tata letak US. Shell belum punya `if`, `for`, dan `$(...)`.
- Berkas disimpan di FAT32: maksimal 4 GB per berkas, tanpa izin berkas.

## Pengujian

```bash
cargo test --release     # SHOTS=dir menyimpan gambar desktop
python3 tests/vm.py dir  # boot di QEMU; butuh image uji, lihat bagian atas berkasnya
```

## Lisensi

Kernel berlisensi GPL-2.0; bila membagikan image, sertakan juga sumber kernelnya. Font Inter dan JetBrains Mono berlisensi OFL (`assets/`).
Ikon, logo, dan latar belakang dibuat untuk proyek ini. Tidak ada aset Apple atau logo Armbian di dalamnya.
