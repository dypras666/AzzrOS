//! The languages of the interface. Text in the program is Indonesian and doubles as the key.
use crate::app::{civil, now_secs};
use std::cell::Cell;

pub const LANGS: [(&str, &str); 6] = [("id", "Bahasa Indonesia"), ("en", "English"), ("ms", "Bahasa Melayu"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch")];

thread_local!(static LANG: Cell<usize> = const { Cell::new(0) });
pub fn set_lang(i: usize) { LANG.set(i.min(LANGS.len() - 1)) }
pub fn lang() -> usize { LANG.get() }

/// The text in the chosen language; anything without a translation stays as it is.
pub fn tr(s: &'static str) -> &'static str {
    match lang() { 0 => s, l => TEXT.iter().find(|r| r[0] == s).map_or(s, |r| r[l]) }
}
/// The same, with `{}` replaced.
pub fn trf(s: &'static str, x: impl std::fmt::Display) -> String { tr(s).replacen("{}", &x.to_string(), 1) }

pub fn decimal() -> char { if matches!(lang(), 1 | 2) { '.' } else { ',' } }
/// The mark between thousands.
pub fn thousands() -> char { if decimal() == ',' { '.' } else { ',' } }
pub fn time(h: u32, m: u32) -> String { format!("{h:02}{}{m:02}", if lang() == 0 { '.' } else { ':' }) }
/// The time and the date, so many hours from UTC.
pub fn now(utc_offset: i32) -> (String, String) {
    let (_, mo, d, h, m, wd) = civil(now_secs() + utc_offset as i64 * 3600);
    (time(h, m), format!("{} {} {}", day(wd as usize), d, month(mo as usize - 1)))
}
pub fn day(i: usize) -> &'static str {
    [["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"], ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"], ["Ahd", "Isn", "Sel", "Rab", "Kha", "Jum", "Sab"],
     ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"], ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."], ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"]][lang()][i % 7]
}
pub fn month(i: usize) -> &'static str {
    [["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"], ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
     ["Jan", "Feb", "Mac", "Apr", "Mei", "Jun", "Jul", "Ogos", "Sep", "Okt", "Nov", "Dis"], ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
     ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."], ["Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sept", "Okt", "Nov", "Dez"]][lang()][i % 12]
}

#[rustfmt::skip]
const TEXT: &[[&str; 6]] = &[
    // Programs and the desktop
    ["Berkas", "Files", "Fail", "Archivos", "Fichiers", "Dateien"],
    ["Terminal", "Terminal", "Terminal", "Terminal", "Terminal", "Terminal"],
    ["Editor Teks", "Text Editor", "Editor Teks", "Editor de texto", "Éditeur de texte", "Texteditor"],
    ["Kalkulator", "Calculator", "Kalkulator", "Calculadora", "Calculatrice", "Rechner"],
    ["Monitor Aktivitas", "Activity Monitor", "Pemantau Aktiviti", "Monitor de actividad", "Moniteur d’activité", "Aktivitätsanzeige"],
    ["Pengaturan", "Settings", "Tetapan", "Ajustes", "Réglages", "Einstellungen"],
    ["Tentang", "About", "Perihal", "Acerca de", "À propos", "Info"],
    ["Pengaturan tidak tersimpan: {}", "Settings were not saved: {}", "Tetapan tidak disimpan: {}", "No se guardaron los ajustes: {}", "Réglages non enregistrés : {}", "Einstellungen nicht gesichert: {}"],
    ["Tentang Komputer Ini", "About This Computer", "Perihal Komputer Ini", "Acerca de este equipo", "À propos de cet ordinateur", "Über diesen Computer"],
    ["Pengaturan…", "Settings…", "Tetapan…", "Ajustes…", "Réglages…", "Einstellungen…"],
    ["Cari…", "Search…", "Cari…", "Buscar…", "Rechercher…", "Suchen…"],
    ["Mulai Ulang…", "Restart…", "Mula Semula…", "Reiniciar…", "Redémarrer…", "Neustart…"],
    ["Matikan…", "Shut Down…", "Matikan…", "Apagar…", "Éteindre…", "Ausschalten…"],
    ["Jendela Berkas Baru", "New Files Window", "Tetingkap Fail Baharu", "Nueva ventana de archivos", "Nouvelle fenêtre Fichiers", "Neues Dateifenster"],
    ["Jendela Baru", "New Window", "Tetingkap Baharu", "Nueva ventana", "Nouvelle fenêtre", "Neues Fenster"],
    ["Keluar dari {}", "Quit {}", "Keluar daripada {}", "Salir de {}", "Quitter {}", "{} beenden"],
    ["Jendela", "Window", "Tetingkap", "Ventana", "Fenêtre", "Fenster"],
    ["Minimalkan", "Minimize", "Kecilkan", "Minimizar", "Réduire", "Minimieren"],
    ["Perbesar", "Zoom", "Besarkan", "Ampliar", "Agrandir", "Zoomen"],
    ["Ubin Kiri", "Tile Left", "Jubin Kiri", "Mosaico izquierda", "Moitié gauche", "Linke Hälfte"],
    ["Ubin Kanan", "Tile Right", "Jubin Kanan", "Mosaico derecha", "Moitié droite", "Rechte Hälfte"],
    ["Tutup", "Close", "Tutup", "Cerrar", "Fermer", "Schließen"],
    ["{} disalin", "{} copied", "{} disalin", "{} copiado", "{} copié", "{} kopiert"],
    ["Simpan dulu dokumen yang belum disimpan.", "Save your unsaved documents first.", "Simpan dahulu dokumen yang belum disimpan.", "Guarda primero los documentos pendientes.", "Enregistrez d’abord vos documents.", "Bitte zuerst offene Dokumente sichern."],
    ["Matikan komputer?", "Shut down the computer?", "Matikan komputer?", "¿Apagar el equipo?", "Éteindre l’ordinateur ?", "Computer ausschalten?"],
    ["Matikan", "Shut Down", "Matikan", "Apagar", "Éteindre", "Ausschalten"],
    ["Mulai ulang komputer?", "Restart the computer?", "Mulakan semula komputer?", "¿Reiniciar el equipo?", "Redémarrer l’ordinateur ?", "Computer neu starten?"],
    ["Mulai Ulang", "Restart", "Mula Semula", "Reiniciar", "Redémarrer", "Neustart"],
    ["Program yang masih berjalan akan dihentikan.", "Programs that are still running will be stopped.", "Program yang masih berjalan akan dihentikan.", "Se cerrarán los programas en ejecución.", "Les programmes en cours seront arrêtés.", "Laufende Programme werden beendet."],
    ["Batal", "Cancel", "Batal", "Cancelar", "Annuler", "Abbrechen"],
    ["Spasi", "Space", "Ruang", "Espacio", "Espace", "Leertaste"],
    ["Cari program, berkas, atau hitung", "Search programs and files, or calculate", "Cari program, fail, atau kira", "Buscar programas, archivos o calcular", "Rechercher ou calculer", "Programme, Dateien suchen oder rechnen"],
    ["Program", "Program", "Program", "Programa", "Programme", "Programm"],
    ["Enter untuk menyalin", "Enter to copy", "Enter untuk menyalin", "Intro para copiar", "Entrée pour copier", "Enter zum Kopieren"],
    ["Penyimpanan tidak ditemukan. Berkas hilang saat komputer mati.", "No storage found. Files are lost when the computer is turned off.", "Storan tidak ditemui. Fail akan hilang apabila komputer dimatikan.", "No hay almacenamiento. Los archivos se perderán al apagar.", "Aucun stockage. Les fichiers seront perdus à l’extinction.", "Kein Speicher gefunden. Dateien gehen beim Ausschalten verloren."],
    ["Terminal gagal dibuka: {}", "Terminal could not be opened: {}", "Terminal gagal dibuka: {}", "No se pudo abrir el terminal: {}", "Impossible d’ouvrir le terminal : {}", "Terminal konnte nicht geöffnet werden: {}"],
    // Files
    ["Beranda", "Home", "Laman Utama", "Inicio", "Accueil", "Startordner"],
    ["Dokumen", "Documents", "Dokumen", "Documentos", "Documents", "Dokumente"],
    ["Unduhan", "Downloads", "Muat Turun", "Descargas", "Téléchargements", "Downloads"],
    ["Tong Sampah", "Trash", "Tong Sampah", "Papelera", "Corbeille", "Papierkorb"],
    ["Sistem", "System", "Sistem", "Sistema", "Système", "System"],
    ["Folder tidak bisa dibuka: {}", "The folder could not be opened: {}", "Folder tidak dapat dibuka: {}", "No se pudo abrir la carpeta: {}", "Impossible d’ouvrir le dossier : {}", "Ordner konnte nicht geöffnet werden: {}"],
    ["Ganti nama gagal: {}", "Could not rename: {}", "Gagal menamakan semula: {}", "No se pudo renombrar: {}", "Impossible de renommer : {}", "Umbenennen fehlgeschlagen: {}"],
    ["Buat folder gagal: {}", "Could not create the folder: {}", "Gagal mencipta folder: {}", "No se pudo crear la carpeta: {}", "Impossible de créer le dossier : {}", "Ordner konnte nicht erstellt werden: {}"],
    ["Kosongkan tong sampah gagal: {}", "Could not empty the trash: {}", "Gagal mengosongkan tong sampah: {}", "No se pudo vaciar la papelera: {}", "Impossible de vider la corbeille : {}", "Papierkorb konnte nicht geleert werden: {}"],
    ["Hapus gagal: {}", "Could not delete: {}", "Gagal memadam: {}", "No se pudo eliminar: {}", "Impossible de supprimer : {}", "Löschen fehlgeschlagen: {}"],
    ["Penyalinan gagal: {}", "Could not copy: {}", "Gagal menyalin: {}", "No se pudo copiar: {}", "Échec de la copie : {}", "Kopieren fehlgeschlagen: {}"],
    ["Pemindahan gagal: {}", "Could not move: {}", "Gagal mengalihkan: {}", "No se pudo mover: {}", "Échec du déplacement : {}", "Bewegen fehlgeschlagen: {}"],
    ["{} siap dipindahkan", "{} is ready to be moved", "{} sedia untuk dialihkan", "{} listo para mover", "{} prêt à être déplacé", "{} kann bewegt werden"],
    ["Folder tidak bisa dipindahkan ke dalam dirinya sendiri.", "A folder cannot be moved into itself.", "Folder tidak dapat dialihkan ke dalam dirinya sendiri.", "Una carpeta no se puede mover dentro de sí misma.", "Un dossier ne peut pas être déplacé dans lui-même.", "Ein Ordner kann nicht in sich selbst bewegt werden."],
    ["Nama tidak valid.", "That name is not valid.", "Nama tidak sah.", "El nombre no es válido.", "Ce nom n’est pas valide.", "Dieser Name ist ungültig."],
    ["Nama itu sudah dipakai.", "That name is already taken.", "Nama itu sudah digunakan.", "Ese nombre ya existe.", "Ce nom est déjà pris.", "Dieser Name ist schon vergeben."],
    ["Ubah", "Edit", "Edit", "Edición", "Édition", "Bearbeiten"],
    ["Buka", "Open", "Buka", "Abrir", "Ouvrir", "Öffnen"],
    ["Folder Baru", "New Folder", "Folder Baharu", "Nueva carpeta", "Nouveau dossier", "Neuer Ordner"],
    ["Ganti Nama", "Rename", "Namakan Semula", "Renombrar", "Renommer", "Umbenennen"],
    ["Salin", "Copy", "Salin", "Copiar", "Copier", "Kopieren"],
    ["Tempel", "Paste", "Tampal", "Pegar", "Coller", "Einsetzen"],
    ["Pindahkan ke Tong Sampah", "Move to Trash", "Alih ke Tong Sampah", "Mover a la papelera", "Mettre à la corbeille", "In den Papierkorb legen"],
    ["Kosongkan Tong Sampah…", "Empty Trash…", "Kosongkan Tong Sampah…", "Vaciar papelera…", "Vider la corbeille…", "Papierkorb leeren…"],
    ["Lihat", "View", "Lihat", "Visualización", "Présentation", "Darstellung"],
    ["Ikon", "Icons", "Ikon", "Iconos", "Icônes", "Symbole"],
    ["Daftar", "List", "Senarai", "Lista", "Liste", "Liste"],
    ["Berkas Tersembunyi", "Hidden Files", "Fail Tersembunyi", "Archivos ocultos", "Fichiers masqués", "Versteckte Dateien"],
    ["Penyalinan lain masih berjalan.", "Another copy is still running.", "Penyalinan lain masih berjalan.", "Aún hay otra copia en curso.", "Une autre copie est en cours.", "Es wird noch kopiert."],
    ["Belum ada berkas yang disalin.", "No file has been copied yet.", "Belum ada fail disalin.", "Aún no se ha copiado ningún archivo.", "Aucun fichier n’a été copié.", "Es wurde noch keine Datei kopiert."],
    ["Sudah berada di tong sampah.", "It is already in the trash.", "Sudah berada dalam tong sampah.", "Ya está en la papelera.", "Déjà dans la corbeille.", "Liegt bereits im Papierkorb."],
    ["Pilih berkas dulu.", "Select a file first.", "Pilih fail dahulu.", "Selecciona antes un archivo.", "Sélectionnez d’abord un fichier.", "Bitte zuerst eine Datei wählen."],
    ["Nama", "Name", "Nama", "Nombre", "Nom", "Name"],
    ["Ukuran", "Size", "Saiz", "Tamaño", "Taille", "Größe"],
    ["Diubah", "Modified", "Diubah", "Modificado", "Modifié", "Geändert"],
    ["Folder", "Folder", "Folder", "Carpeta", "Dossier", "Ordner"],
    ["Folder ini kosong", "This folder is empty", "Folder ini kosong", "Esta carpeta está vacía", "Ce dossier est vide", "Dieser Ordner ist leer"],
    ["Nama baru", "New name", "Nama baharu", "Nombre nuevo", "Nouveau nom", "Neuer Name"],
    ["Ganti", "Rename", "Tukar", "Cambiar", "Renommer", "Ändern"],
    ["Nama folder", "Folder name", "Nama folder", "Nombre", "Nom du dossier", "Ordnername"],
    ["Buat", "Create", "Cipta", "Crear", "Créer", "Erstellen"],
    ["Hapus permanen semua isi tong sampah?", "Delete everything in the trash for good?", "Padam semua isi tong sampah selamanya?", "¿Vaciar la papelera para siempre?", "Vider la corbeille définitivement ?", "Papierkorb endgültig leeren?"],
    ["Hapus", "Delete", "Padam", "Eliminar", "Supprimer", "Löschen"],
    // Text editor and terminal
    ["Berkas tidak bisa dibuka: {}", "The file could not be opened: {}", "Fail tidak dapat dibuka: {}", "No se pudo abrir el archivo: {}", "Impossible d’ouvrir le fichier : {}", "Datei konnte nicht geöffnet werden: {}"],
    ["Itu bukan berkas biasa.", "That is not a regular file.", "Itu bukan fail biasa.", "No es un archivo normal.", "Ce n’est pas un fichier ordinaire.", "Das ist keine normale Datei."],
    ["Berkas lebih dari 8 MB, terlalu besar untuk editor ini.", "The file is over 8 MB, too large for this editor.", "Fail melebihi 8 MB, terlalu besar untuk editor ini.", "El archivo supera los 8 MB: es demasiado grande.", "Ce fichier dépasse 8 Mo : il est trop volumineux.", "Die Datei ist mit über 8 MB zu groß."],
    ["Ini bukan berkas teks.", "This is not a text file.", "Ini bukan fail teks.", "No es un archivo de texto.", "Ce n’est pas un fichier texte.", "Das ist keine Textdatei."],
    ["Tanpa Judul", "Untitled", "Tanpa Tajuk", "Sin título", "Sans titre", "Ohne Titel"],
    ["{} (diubah)", "{} (edited)", "{} (diubah)", "{} (modificado)", "{} (modifié)", "{} (bearbeitet)"],
    ["Tersimpan", "Saved", "Disimpan", "Guardado", "Enregistré", "Gesichert"],
    ["Gagal menyimpan: {}", "Could not save: {}", "Gagal menyimpan: {}", "No se pudo guardar: {}", "Échec de l’enregistrement : {}", "Sichern fehlgeschlagen: {}"],
    ["Nama itu sudah dipakai. Pilih nama lain.", "That name is already taken. Choose another.", "Nama itu sudah digunakan. Pilih nama lain.", "Ese nombre ya existe. Elige otro.", "Ce nom est déjà pris. Choisissez-en un autre.", "Dieser Name ist schon vergeben."],
    ["Simpan", "Save", "Simpan", "Guardar", "Enregistrer", "Sichern"],
    ["Urungkan", "Undo", "Buat Asal", "Deshacer", "Annuler l’action", "Widerrufen"],
    ["Ulangi", "Redo", "Buat Semula", "Rehacer", "Rétablir", "Wiederholen"],
    ["Potong", "Cut", "Potong", "Cortar", "Couper", "Ausschneiden"],
    ["Pilih Semua", "Select All", "Pilih Semua", "Seleccionar todo", "Tout sélectionner", "Alles auswählen"],
    ["Simpan di folder Dokumen dengan nama", "Save in the Documents folder as", "Simpan dalam folder Dokumen sebagai", "Guardar en Documentos con el nombre", "Enregistrer dans Documents sous le nom", "Im Ordner Dokumente sichern als"],
    ["Simpan perubahan sebelum menutup?", "Save changes before closing?", "Simpan perubahan sebelum menutup?", "¿Guardar los cambios antes de cerrar?", "Enregistrer avant de fermer ?", "Vor dem Schließen sichern?"],
    ["Perubahan yang tidak disimpan akan hilang.", "Changes you do not save will be lost.", "Perubahan yang tidak disimpan akan hilang.", "Los cambios sin guardar se perderán.", "Les modifications non enregistrées seront perdues.", "Nicht gesicherte Änderungen gehen verloren."],
    ["Jangan Simpan", "Don’t Save", "Jangan Simpan", "No guardar", "Ne pas enregistrer", "Nicht sichern"],
    ["Bersihkan", "Clear", "Kosongkan", "Limpiar", "Effacer", "Leeren"],
    // Calculator and activity monitor
    ["Tidak valid", "Not valid", "Tidak sah", "No válido", "Non valide", "Ungültig"],
    ["Proses", "Process", "Proses", "Proceso", "Processus", "Prozess"],
    ["Hentikan Proses", "Stop Process", "Hentikan Proses", "Detener proceso", "Arrêter le processus", "Prozess beenden"],
    ["Paksa Berhenti", "Force Stop", "Paksa Berhenti", "Forzar detención", "Forcer l’arrêt", "Sofort beenden"],
    ["Proses init tidak bisa dihentikan.", "The init process cannot be stopped.", "Proses init tidak dapat dihentikan.", "El proceso init no se puede detener.", "Le processus init ne peut pas être arrêté.", "Der Prozess init kann nicht beendet werden."],
    ["Gagal menghentikan proses {}.", "Process {} could not be stopped.", "Gagal menghentikan proses {}.", "No se pudo detener el proceso {}.", "Impossible d’arrêter le processus {}.", "Prozess {} konnte nicht beendet werden."],
    ["Pilih proses dulu.", "Select a process first.", "Pilih proses dahulu.", "Selecciona antes un proceso.", "Sélectionnez d’abord un processus.", "Bitte zuerst einen Prozess wählen."],
    ["Memori", "Memory", "Memori", "Memoria", "Mémoire", "Speicher"],
    ["Hentikan", "Stop", "Hentikan", "Detener", "Arrêter", "Beenden"],
    ["{} proses", "{} processes", "{} proses", "{} procesos", "{} processus", "{} Prozesse"],
    // About and settings
    ["Perangkat", "Device", "Peranti", "Dispositivo", "Appareil", "Gerät"],
    ["Tidak dikenal", "Unknown", "Tidak diketahui", "Desconocido", "Inconnu", "Unbekannt"],
    ["Prosesor", "Processor", "Pemproses", "Procesador", "Processeur", "Prozessor"],
    ["{} inti", "{} cores", "{} teras", "{} núcleos", "{} coeurs", "{} Kerne"],
    ["Tidak diketahui", "Unknown", "Tidak diketahui", "Desconocida", "Inconnue", "Unbekannt"],
    ["Pratinjau", "Preview", "Pratonton", "Vista previa", "Aperçu", "Vorschau"],
    ["Versi {}, kernel dari Armbian", "Version {}, kernel by Armbian", "Versi {}, kernel daripada Armbian", "Versión {}, kernel de Armbian", "Version {}, noyau d’Armbian", "Version {}, Kernel von Armbian"],
    ["Tampilan", "Appearance", "Penampilan", "Apariencia", "Apparence", "Erscheinungsbild"],
    ["Latar Belakang", "Wallpaper", "Kertas Dinding", "Fondo", "Fond d’écran", "Hintergrund"],
    ["Waktu", "Time", "Masa", "Hora", "Heure", "Uhrzeit"],
    ["Jaringan", "Network", "Rangkaian", "Red", "Réseau", "Netzwerk"],
    ["Bahasa", "Language", "Bahasa", "Idioma", "Langue", "Sprache"],
    ["Kernel", "Kernel", "Kernel", "Kernel", "Noyau", "Kernel"],
    ["Terang", "Light", "Cerah", "Claro", "Clair", "Hell"],
    ["Gelap", "Dark", "Gelap", "Oscuro", "Sombre", "Dunkel"],
    ["Warna aksen", "Accent colour", "Warna aksen", "Color de acento", "Couleur d’accentuation", "Akzentfarbe"],
    ["Senja", "Dusk", "Senja", "Ocaso", "Crépuscule", "Dämmerung"],
    ["Laguna", "Lagoon", "Lagun", "Laguna", "Lagon", "Lagune"],
    ["Hutan", "Forest", "Hutan", "Bosque", "Forêt", "Wald"],
    ["Malam", "Night", "Malam", "Noche", "Nuit", "Nacht"],
    ["WIB +7, WITA +8, WIT +9", "Jakarta +7, Singapore +8, Tokyo +9", "Malaysia +8, Jakarta +7", "Sin horario de verano automático", "Pas d’heure d’été automatique", "Keine automatische Sommerzeit"],
    ["Belum tersambung. Colokkan kabel LAN.", "Not connected. Plug in a network cable.", "Belum bersambung. Pasangkan kabel LAN.", "Sin conexión. Conecta un cable de red.", "Non connecté. Branchez un câble réseau.", "Nicht verbunden. Bitte Netzwerkkabel anschließen."],
    // Updates
    ["Stabil", "Stable", "Stabil", "Estable", "Stable", "Stabil"],
    ["Terbaru", "Latest", "Terkini", "Reciente", "Récent", "Neueste"],
    ["Periksa", "Check", "Semak", "Buscar", "Vérifier", "Suchen"],
    ["Pasang", "Install", "Pasang", "Instalar", "Installer", "Installieren"],
    ["Memeriksa…", "Checking…", "Menyemak…", "Buscando…", "Vérification…", "Suche läuft…"],
    ["Mengunduh {}%", "Downloading {}%", "Memuat turun {}%", "Descargando {} %", "Téléchargement {} %", "Laden: {} %"],
    ["Membongkar {}%", "Unpacking {}%", "Membongkar {}%", "Descomprimiendo {} %", "Décompression {} %", "Entpacken: {} %"],
    ["Memasang {}%", "Installing {}%", "Memasang {}%", "Instalando {} %", "Installation {} %", "Installieren: {} %"],
    ["{} dipakai setelah mulai ulang.", "{} will be used after a restart.", "{} digunakan selepas mula semula.", "{} se usará tras reiniciar.", "{} sera utilisé au redémarrage.", "{} wird nach dem Neustart benutzt."],
    ["Gagal: {}", "Failed: {}", "Gagal: {}", "Error: {}", "Échec : {}", "Fehler: {}"],
    ["Pembaruan", "Updates", "Kemas Kini", "Actualizaciones", "Mises à jour", "Updates"],
    ["Jeda", "Pause", "Jeda", "Pausar", "Pause", "Pause"],
    ["Lanjutkan", "Resume", "Sambung", "Continuar", "Reprendre", "Fortsetzen"],
    ["Batalkan", "Cancel", "Batalkan", "Cancelar", "Annuler", "Abbrechen"],
    ["Yakin?", "Are you sure?", "Pasti?", "¿Seguro?", "Vraiment ?", "Sicher?"],
    ["Versi Sebelumnya", "Previous Version", "Versi Terdahulu", "Versión anterior", "Version précédente", "Frühere Version"],
    ["Rincian", "Details", "Butiran", "Detalles", "Détails", "Details"],
    ["Kernel Linux", "Linux Kernel", "Kernel Linux", "Kernel Linux", "Noyau Linux", "Linux-Kernel"],
    ["Belum diperiksa", "Not checked yet", "Belum disemak", "Sin comprobar", "Pas encore vérifié", "Noch nicht geprüft"],
    ["Sudah terbaru", "Up to date", "Sudah terkini", "Actualizado", "À jour", "Aktuell"],
    ["Perbaikan keamanan", "Security fix", "Pembaikan keselamatan", "Corrección de seguridad", "Correctif de sécurité", "Sicherheitskorrektur"],
    ["Perbaikan", "Patch", "Pembaikan", "Corrección", "Correctif", "Fehlerkorrektur"],
    ["Versi baru", "New version", "Versi baharu", "Nueva versión", "Nouvelle version", "Neue Version"],
    ["Pembaruan tersedia.", "Updates are available.", "Kemas kini tersedia.", "Hay actualizaciones.", "Des mises à jour sont disponibles.", "Updates sind verfügbar."],
    ["Semua sudah terbaru. Diperiksa pukul {}.", "Everything is up to date. Checked at {}.", "Semuanya terkini. Disemak pada {}.", "Todo está actualizado. Comprobado a las {}.", "Tout est à jour. Vérifié à {}.", "Alles ist aktuell. Geprüft um {}."],
    ["{} belum selesai", "{} is not finished", "{} belum selesai", "{} sin terminar", "{} : inachevé", "{} ist nicht fertig"],
    ["Koneksi terputus. Mencoba lagi sendiri…", "Connection lost. Trying again by itself…", "Sambungan terputus. Mencuba lagi sendiri…", "Conexión perdida. Reintentando…", "Connexion perdue. Nouvel essai…", "Verbindung verloren. Neuer Versuch…"],
    ["versi bawaan", "the built-in version", "versi asal", "la versión incluida", "la version d’origine", "die Originalversion"],
    ["Bila versi baru gagal, versi sebelumnya dipakai lagi otomatis.", "If a new version fails, the previous one returns by itself.", "Jika versi baharu gagal, versi terdahulu digunakan semula.", "Si la nueva versión falla, vuelve la anterior.", "Si la nouvelle version échoue, la précédente revient.", "Startet eine neue Version nicht, kommt die frühere zurück."],
    ["{} gagal dijalankan. Versi sebelumnya dipakai lagi.", "{} did not work. The previous version is back.", "{} gagal dijalankan. Versi terdahulu digunakan semula.", "{} no funcionó. Ha vuelto la versión anterior.", "{} n’a pas fonctionné. La version précédente est revenue.", "{} lief nicht. Die frühere Version ist zurück."],
    ["Sekarang memakai {}.", "Now running {}.", "Kini menggunakan {}.", "Ahora se usa {}.", "{} est maintenant utilisé.", "Jetzt läuft {}."],
    ["Pembaruan belum selesai. Lanjutkan di Pengaturan.", "An update is not finished. Resume it in Settings.", "Kemas kini belum selesai. Sambung dalam Tetapan.", "Hay una actualización sin terminar. Continúala en Ajustes.", "Une mise à jour est inachevée. Reprenez-la dans Réglages.", "Ein Update ist nicht fertig. In den Einstellungen fortsetzen."],
    ["Server pembaruan AzzrOS belum diatur.", "No AzzrOS update server is set.", "Pelayan kemas kini AzzrOS belum ditetapkan.", "No hay servidor de AzzrOS configurado.", "Aucun serveur AzzrOS n’est défini.", "Kein AzzrOS-Server eingestellt."],
    ["Hanya admin yang bisa memasang pembaruan.", "Only administrators can install updates.", "Hanya pentadbir boleh memasang kemas kini.", "Solo un administrador puede instalar actualizaciones.", "Seul un administrateur peut installer les mises à jour.", "Nur Administratoren können Updates installieren."],
    ["Ruang disk tidak cukup.", "There is not enough disk space.", "Ruang cakera tidak mencukupi.", "No hay espacio suficiente en el disco.", "L’espace disque est insuffisant.", "Zu wenig Speicherplatz."],
    ["Tidak ada disk untuk menyimpan pembaruan.", "There is no disk to keep updates on.", "Tiada cakera untuk menyimpan kemas kini.", "No hay disco para guardar actualizaciones.", "Aucun disque pour garder les mises à jour.", "Kein Speicher für Updates vorhanden."],
    ["Isi unduhan tidak asli. Coba lagi nanti.", "The download is not genuine. Try again later.", "Muat turun tidak tulen. Cuba lagi nanti.", "La descarga no es auténtica. Inténtalo más tarde.", "Le téléchargement n’est pas authentique. Réessayez plus tard.", "Der Download ist nicht echt. Später erneut versuchen."],
    ["Versi baru masih diuji. Coba lagi sebentar.", "The new version is still being tested. Try again shortly.", "Versi baharu masih diuji. Cuba sebentar lagi.", "La nueva versión aún se está probando. Inténtalo en un momento.", "La nouvelle version est encore à l’essai. Réessayez bientôt.", "Die neue Version wird noch geprüft. Gleich erneut versuchen."],
    ["Versi ini tidak bisa berjalan di komputer ini.", "This version cannot run on this computer.", "Versi ini tidak boleh berjalan pada komputer ini.", "Esta versión no funciona en este equipo.", "Cette version ne marche pas sur cet ordinateur.", "Diese Version läuft nicht auf diesem Computer."],
    ["Koneksi terputus.", "The connection was lost.", "Sambungan terputus.", "Se perdió la conexión.", "La connexion a été perdue.", "Die Verbindung wurde getrennt."],
    ["Tidak ada koneksi internet.", "There is no internet connection.", "Tiada sambungan internet.", "No hay conexión a internet.", "Pas de connexion à Internet.", "Keine Internetverbindung."],
    // Wizard, login and accounts
    ["Selamat datang", "Welcome", "Selamat datang", "Te damos la bienvenida", "Bienvenue", "Willkommen"],
    ["Pilih bahasa untuk komputer ini.", "Choose the language of this computer.", "Pilih bahasa untuk komputer ini.", "Elige el idioma de este equipo.", "Choisissez la langue de cet ordinateur.", "Wähle die Sprache dieses Computers."],
    ["Komputer ini", "This computer", "Komputer ini", "Este equipo", "Cet ordinateur", "Dieser Computer"],
    ["Dengan nama ini komputer dikenali di jaringan.", "Other devices on the network see this name.", "Dengan nama ini komputer dikenali di rangkaian.", "Con este nombre se ve el equipo en la red.", "L’ordinateur porte ce nom sur le réseau.", "Unter diesem Namen erscheint er im Netzwerk."],
    ["Nama komputer", "Computer name", "Nama komputer", "Nombre del equipo", "Nom de l’ordinateur", "Computername"],
    ["Zona waktu", "Time zone", "Zon masa", "Zona horaria", "Fuseau horaire", "Zeitzone"],
    ["Sekarang {}", "It is now {}", "Sekarang {}", "Ahora son las {}", "Il est {}", "Jetzt ist es {}"],
    ["Buat akun", "Create an account", "Cipta akaun", "Crea una cuenta", "Créer un compte", "Konto anlegen"],
    ["Akun pertama ini menjadi admin.", "This first account is the administrator.", "Akaun pertama ini menjadi pentadbir.", "Esta primera cuenta es la del administrador.", "Ce premier compte est l’administrateur.", "Dieses erste Konto ist der Administrator."],
    ["Nama lengkap", "Full name", "Nama penuh", "Nombre completo", "Nom complet", "Vollständiger Name"],
    ["Nama pengguna", "User name", "Nama pengguna", "Nombre de usuario", "Nom d’utilisateur", "Benutzername"],
    ["Kata sandi", "Password", "Kata laluan", "Contraseña", "Mot de passe", "Passwort"],
    ["Ulangi kata sandi", "Repeat the password", "Ulang kata laluan", "Repite la contraseña", "Répétez le mot de passe", "Passwort wiederholen"],
    ["Masuk tanpa kata sandi saat komputer dinyalakan", "Log in without a password when the computer starts", "Log masuk tanpa kata laluan apabila komputer dihidupkan", "Entrar sin contraseña al encender el equipo", "Ouvrir la session sans mot de passe au démarrage", "Beim Einschalten ohne Passwort anmelden"],
    ["Semua ini bisa diubah lagi di Pengaturan.", "You can change all of this later in Settings.", "Semua ini boleh diubah lagi dalam Tetapan.", "Todo esto se puede cambiar luego en Ajustes.", "Tout cela se change ensuite dans Réglages.", "Das alles lässt sich später in den Einstellungen ändern."],
    ["Lanjut", "Continue", "Teruskan", "Continuar", "Continuer", "Weiter"],
    ["Kembali", "Back", "Kembali", "Atrás", "Retour", "Zurück"],
    ["Selesai", "Finish", "Selesai", "Terminar", "Terminer", "Fertig"],
    ["Menyiapkan…", "Setting up…", "Menyediakan…", "Preparando…", "Préparation…", "Einrichten…"],
    ["Masuk", "Log In", "Log Masuk", "Entrar", "Se connecter", "Anmelden"],
    ["Buka Kunci", "Unlock", "Buka Kunci", "Desbloquear", "Déverrouiller", "Entsperren"],
    ["Kunci Layar", "Lock Screen", "Kunci Skrin", "Bloquear pantalla", "Verrouiller l’écran", "Bildschirm sperren"],
    ["Keluar Akun…", "Log Out…", "Log Keluar…", "Cerrar sesión…", "Fermer la session…", "Abmelden…"],
    ["Keluar dari akun ini?", "Log out of this account?", "Log keluar daripada akaun ini?", "¿Cerrar la sesión?", "Fermer la session ?", "Von diesem Konto abmelden?"],
    ["Keluar", "Log Out", "Log Keluar", "Cerrar sesión", "Fermer la session", "Abmelden"],
    ["Nama pengguna diawali huruf, lalu hanya a-z, 0-9, - dan _.", "A user name starts with a letter and has only a-z, 0-9, - and _.", "Nama pengguna bermula dengan huruf, kemudian hanya a-z, 0-9, - dan _.", "El nombre de usuario empieza con una letra y solo lleva a-z, 0-9, - y _.", "Le nom d’utilisateur commence par une lettre, puis a-z, 0-9, - et _.", "Der Benutzername beginnt mit einem Buchstaben und hat nur a-z, 0-9, - und _."],
    ["Nama pengguna itu sudah dipakai.", "That user name is already taken.", "Nama pengguna itu sudah digunakan.", "Ese nombre de usuario ya existe.", "Ce nom d’utilisateur est déjà pris.", "Dieser Benutzername ist schon vergeben."],
    ["Nama lengkap tidak boleh berisi : atau koma.", "The full name cannot contain : or a comma.", "Nama penuh tidak boleh mengandungi : atau koma.", "El nombre completo no puede llevar : ni comas.", "Le nom complet ne peut contenir ni : ni virgule.", "Der Name darf weder : noch Komma enthalten."],
    ["Nama komputer hanya boleh berisi a-z, 0-9 dan -.", "A computer name can only have a-z, 0-9 and -.", "Nama komputer hanya boleh mengandungi a-z, 0-9 dan -.", "El nombre del equipo solo puede llevar a-z, 0-9 y -.", "Le nom de l’ordinateur n’accepte que a-z, 0-9 et -.", "Der Computername darf nur a-z, 0-9 und - enthalten."],
    ["Kata sandi minimal 6 karakter.", "The password needs at least 6 characters.", "Kata laluan sekurang-kurangnya 6 aksara.", "La contraseña necesita al menos 6 caracteres.", "Le mot de passe doit avoir au moins 6 caractères.", "Das Passwort braucht mindestens 6 Zeichen."],
    ["Kata sandi berisi karakter yang tidak bisa diketik.", "The password has characters that cannot be typed.", "Kata laluan mengandungi aksara yang tidak boleh ditaip.", "La contraseña tiene caracteres que no se pueden teclear.", "Le mot de passe contient des caractères impossibles à saisir.", "Das Passwort enthält Zeichen, die man nicht tippen kann."],
    ["Kata sandi salah.", "Wrong password.", "Kata laluan salah.", "Contraseña incorrecta.", "Mot de passe incorrect.", "Falsches Passwort."],
    ["Kedua kata sandi tidak sama.", "The two passwords are not the same.", "Kedua-dua kata laluan tidak sama.", "Las dos contraseñas no coinciden.", "Les deux mots de passe sont différents.", "Die beiden Passwörter sind verschieden."],
    ["Akun itu tidak ada.", "There is no such account.", "Akaun itu tidak wujud.", "Esa cuenta no existe.", "Ce compte n’existe pas.", "Dieses Konto gibt es nicht."],
    ["Ini satu-satunya admin di komputer ini.", "This is the only administrator of this computer.", "Ini satu-satunya pentadbir komputer ini.", "Es el único administrador de este equipo.", "C’est le seul administrateur de cet ordinateur.", "Das ist der einzige Administrator dieses Computers."],
    ["Akun itu masih menjalankan program.", "That account still has programs running.", "Akaun itu masih menjalankan program.", "Esa cuenta aún tiene programas en marcha.", "Ce compte a encore des programmes en cours.", "In diesem Konto laufen noch Programme."],
    ["Pengguna", "Users", "Pengguna", "Usuarios", "Utilisateurs", "Benutzer"],
    ["Admin", "Administrator", "Pentadbir", "Administrador", "Administrateur", "Administrator"],
    ["Akun Baru", "New Account", "Akaun Baharu", "Cuenta nueva", "Nouveau compte", "Neues Konto"],
    ["Ganti Kata Sandi", "Change Password", "Tukar Kata Laluan", "Cambiar contraseña", "Changer le mot de passe", "Passwort ändern"],
    ["Hanya admin yang bisa mengelola akun lain.", "Only administrators can manage other accounts.", "Hanya pentadbir boleh mengurus akaun lain.", "Solo un administrador gestiona otras cuentas.", "Seul un administrateur gère les autres comptes.", "Nur Administratoren verwalten andere Konten."],
    ["Kata sandi baru untuk {}", "New password for {}", "Kata laluan baharu untuk {}", "Contraseña nueva de {}", "Nouveau mot de passe de {}", "Neues Passwort für {}"],
    ["Hapus akun {}?", "Delete the account {}?", "Padam akaun {}?", "¿Eliminar la cuenta {}?", "Supprimer le compte {} ?", "Konto {} löschen?"],
    ["Cabut hak admin dari {}?", "Make {} an ordinary user?", "Tarik balik hak pentadbir {}?", "¿Quitar a {} los permisos de administrador?", "Retirer les droits d’administrateur à {} ?", "{} die Administratorrechte entziehen?"],
    ["Jadikan {} admin?", "Make {} an administrator?", "Jadikan {} pentadbir?", "¿Hacer administrador a {}?", "Faire de {} un administrateur ?", "{} zum Administrator machen?"],
    ["Minta kata sandi {} saat komputer dinyalakan?", "Ask for the password of {} when the computer starts?", "Minta kata laluan {} apabila komputer dihidupkan?", "¿Pedir la contraseña de {} al encender el equipo?", "Demander le mot de passe de {} au démarrage ?", "Beim Einschalten nach dem Passwort von {} fragen?"],
    ["Masuk sebagai {} tanpa kata sandi saat komputer dinyalakan?", "Log in as {} without a password when the computer starts?", "Log masuk sebagai {} tanpa kata laluan apabila komputer dihidupkan?", "¿Entrar como {} sin contraseña al encender el equipo?", "Ouvrir la session de {} sans mot de passe au démarrage ?", "Beim Einschalten {} ohne Passwort anmelden?"],
    ["Kata sandi {}", "Password of {}", "Kata laluan {}", "Contraseña de {}", "Mot de passe de {}", "Passwort von {}"],
    ["Kata sandi baru", "New password", "Kata laluan baharu", "Contraseña nueva", "Nouveau mot de passe", "Neues Passwort"],
    ["Kata sandi sekarang", "Current password", "Kata laluan semasa", "Contraseña actual", "Mot de passe actuel", "Aktuelles Passwort"],
    ["Hapus juga semua berkasnya", "Delete all of its files too", "Padam juga semua failnya", "Eliminar también todos sus archivos", "Supprimer aussi tous ses fichiers", "Auch alle Dateien löschen"],
    // Lock screen settings
    ["Layar Kunci", "Lock Screen", "Skrin Kunci", "Pantalla de bloqueo", "Écran de verrouillage", "Sperrbildschirm"],
    ["Bila tidak dipakai selama", "When not used for", "Apabila tidak digunakan selama", "Sin uso durante", "Après une inactivité de", "Bei Inaktivität nach"],
    ["{} menit", "{} min", "{} minit", "{} min", "{} min", "{} Min."],
    ["Screensaver", "Screen saver", "Penyelamat skrin", "Salvapantallas", "Économiseur d’écran", "Bildschirmschoner"],
    ["Jam", "Clock", "Jam", "Reloj", "Horloge", "Uhr"],
    ["Layar Mati", "Screen Off", "Skrin Mati", "Pantalla apagada", "Écran éteint", "Bildschirm aus"],
    ["Tidak Ada", "None", "Tiada", "Ninguno", "Aucun", "Keiner"],
    ["Kunci otomatis, lalu minta kata sandi", "Lock automatically and ask for the password", "Kunci secara automatik, kemudian minta kata laluan", "Bloquear automáticamente y pedir la contraseña", "Verrouiller automatiquement et demander le mot de passe", "Automatisch sperren und nach dem Passwort fragen"],
    ["Hanya admin yang boleh melakukan itu.", "Only administrators can do that.", "Hanya pentadbir boleh melakukannya.", "Solo un administrador puede hacer eso.", "Seul un administrateur peut faire cela.", "Das dürfen nur Administratoren."],
];

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCES: [&str; 16] = [include_str!("saver.rs"), include_str!("apps/users.rs"), include_str!("gate.rs"), include_str!("app.rs"), include_str!("wm.rs"), include_str!("linux.rs"), include_str!("wallpaper.rs"), include_str!("apps/mod.rs"), include_str!("apps/files.rs"),
        include_str!("apps/editor.rs"), include_str!("apps/calc.rs"), include_str!("apps/monitor.rs"), include_str!("apps/settings.rs"), include_str!("apps/about.rs"), include_str!("apps/terminal.rs"), include_str!("apps/update.rs")];
    #[test] fn every_text_is_translated() {
        for s in SOURCES { for f in ["tr(\"", "trf(\""] { for p in s.split(f).skip(1) {
            let k = p.split('"').next().unwrap();
            assert!(TEXT.iter().any(|r| r[0] == k), "no translation for {k:?}");
        } } }
    }
    #[test] fn the_table_is_sound() {
        for (i, r) in TEXT.iter().enumerate() {
            assert!(!TEXT[..i].iter().any(|q| q[0] == r[0]), "{} is listed twice", r[0]);
            assert!(SOURCES.iter().any(|s| s.contains(&format!("\"{}\"", r[0]))), "{} is not used", r[0]);
            for t in r { assert_eq!(t.matches("{}").count(), r[0].matches("{}").count(), "{t}"); assert!(!t.is_empty()) }
        }
    }
    #[test] fn the_fonts_have_every_letter() {
        let dates = (0..LANGS.len()).flat_map(|l| { set_lang(l); (0..12).map(month).chain((0..7).map(day)).collect::<Vec<_>>() });
        let all: String = TEXT.iter().flatten().copied().chain(LANGS.iter().map(|l| l.1)).chain(dates).collect();
        // Signs between them on the updates page.
        for c in all.chars().chain("·•/".chars()) { assert!(crate::gfx::has_glyph(c), "the font lacks {c:?}") }
    }
}
