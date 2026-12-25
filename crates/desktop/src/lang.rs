//! The languages of the interface. Text in the program is Indonesian and doubles as the key.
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
pub fn time(h: u32, m: u32) -> String { format!("{h:02}{}{m:02}", if lang() == 0 { '.' } else { ':' }) }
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
    // Kernel updates
    ["Sedang dipakai", "In use", "Sedang digunakan", "En uso", "Utilisé", "In Benutzung"],
    ["Bawaan", "Built in", "Terbina dalam", "Incluido", "D’origine", "Mitgeliefert"],
    ["Stabil", "Stable", "Stabil", "Estable", "Stable", "Stabil"],
    ["Terbaru", "Latest", "Terkini", "Reciente", "Récent", "Neueste"],
    ["Periksa", "Check", "Semak", "Buscar", "Vérifier", "Suchen"],
    ["Pasang", "Install", "Pasang", "Instalar", "Installer", "Installieren"],
    ["Pakai Bawaan", "Use Built-in", "Guna Asal", "Usar incluido", "Noyau d’origine", "Original nutzen"],
    ["Memeriksa…", "Checking…", "Menyemak…", "Buscando…", "Vérification…", "Suche läuft…"],
    ["Mengunduh {}%", "Downloading {}%", "Memuat turun {}%", "Descargando {} %", "Téléchargement {} %", "Laden: {} %"],
    ["Membongkar {}%", "Unpacking {}%", "Membongkar {}%", "Descomprimiendo {} %", "Décompression {} %", "Entpacken: {} %"],
    ["Memasang {}%", "Installing {}%", "Memasang {}%", "Instalando {} %", "Installation {} %", "Installieren: {} %"],
    ["Tersedia: {}", "Available: {}", "Tersedia: {}", "Disponible: {}", "Disponible : {}", "Verfügbar: {}"],
    ["Kernel ini sudah yang terbaru.", "This kernel is up to date.", "Kernel ini sudah yang terkini.", "Este kernel está actualizado.", "Ce noyau est à jour.", "Dieser Kernel ist aktuell."],
    ["{} dipakai setelah mulai ulang.", "{} will be used after a restart.", "{} digunakan selepas mula semula.", "{} se usará tras reiniciar.", "{} sera utilisé au redémarrage.", "{} wird nach dem Neustart benutzt."],
    ["Kernel bawaan dipakai setelah mulai ulang.", "The built-in kernel will be used after a restart.", "Kernel asal digunakan selepas mula semula.", "El kernel incluido se usará tras reiniciar.", "Le noyau d’origine sera utilisé au redémarrage.", "Nach dem Neustart läuft der Original-Kernel."],
    ["{} gagal dijalankan dan tidak dipakai.", "{} failed to start and is not used.", "{} gagal dimulakan dan tidak digunakan.", "{} no arrancó y no se usa.", "{} n’a pas démarré ; il n’est pas utilisé.", "{} startete nicht und wird nicht benutzt."],
    ["Gagal: {}", "Failed: {}", "Gagal: {}", "Error: {}", "Échec : {}", "Fehler: {}"],
    ["Bila kernel baru gagal, yang lama dipakai lagi otomatis.", "If a new kernel fails, the old one returns by itself.", "Jika kernel baharu gagal, yang lama digunakan semula.", "Si el nuevo kernel falla, vuelve el anterior.", "Si le nouveau noyau échoue, l’ancien revient.", "Startet ein neuer Kernel nicht, kommt der alte zurück."],
];

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCES: [&str; 12] = [include_str!("app.rs"), include_str!("wm.rs"), include_str!("linux.rs"), include_str!("wallpaper.rs"), include_str!("apps/mod.rs"), include_str!("apps/files.rs"),
        include_str!("apps/editor.rs"), include_str!("apps/calc.rs"), include_str!("apps/monitor.rs"), include_str!("apps/settings.rs"), include_str!("apps/about.rs"), include_str!("apps/terminal.rs")];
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
        for c in all.chars() { assert!(crate::gfx::has_glyph(c), "the font lacks {c:?}") }
    }
}
