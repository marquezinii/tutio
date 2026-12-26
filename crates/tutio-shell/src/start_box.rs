//! What Windows' own message box says when Tutio can't start. There is no page yet to say it
//! (Android's says the same, `StartError.svelte`), so these few sentences are here and not with
//! the interface's texts, outside `scripts/i18n.test.mjs`: keep them few.

use std::path::Path;

/// Where the box offers to go for a version that starts.
#[cfg(windows)]
pub const SITE: &str = "https://tutio.online/";

struct Words {
    failed: &'static str,
    /// The disk is full, the file is in use, an update's migration failed: the data is whole.
    unread: &'static str,
    /// A version that can't open the data never gets to update itself.
    site: &'static str,
    /// Followed by the file and by `damaged_after`.
    damaged: &'static str,
    damaged_after: &'static str,
}

const EN: Words = Words {
    failed: "Tutio couldn't start.",
    unread: "It couldn't read or save its data on this PC. Check that there's free space on the disk and restart the PC.",
    site: "If that doesn't help: open tutio.online to download the latest version? Installing it keeps your data.",
    damaged: "Its data on this PC is damaged. Restarting the PC may help. If it doesn't, rename this file and open Tutio again to start fresh:",
    damaged_after: "What was synced comes back when you sign in.",
};

const PT: Words = Words {
    failed: "O Tutio não conseguiu abrir.",
    unread: "Ele não conseguiu ler ou salvar os dados neste PC. Veja se há espaço livre no disco e reinicie o PC.",
    site: "Se não resolver: abrir tutio.online para baixar a versão mais nova? Instalar por cima mantém os seus dados.",
    damaged: "Os dados dele neste PC estão danificados. Reiniciar o PC pode ajudar. Se não ajudar, renomeie este arquivo e abra o Tutio de novo para começar do zero:",
    damaged_after: "O que foi sincronizado volta quando você entrar na conta.",
};

const ES: Words = Words {
    failed: "Tutio no pudo abrirse.",
    unread: "No pudo leer o guardar sus datos en este PC. Comprueba que haya espacio libre en el disco y reinicia el PC.",
    site: "Si no se arregla: ¿abrir tutio.online para descargar la última versión? Al instalarla se conservan tus datos.",
    damaged: "Sus datos en este PC están dañados. Reiniciar el PC puede ayudar. Si no, cambia el nombre de este archivo y abre Tutio de nuevo para empezar de cero:",
    damaged_after: "Lo que se sincronizó vuelve cuando inicies sesión.",
};

const FR: Words = Words {
    failed: "Tutio n'a pas pu démarrer.",
    unread: "Il n'a pas pu lire ou enregistrer ses données sur ce PC. Vérifiez qu'il reste de l'espace libre sur le disque et redémarrez le PC.",
    site: "Si cela ne suffit pas : ouvrir tutio.online pour télécharger la dernière version ? L'installer conserve vos données.",
    damaged: "Ses données sur ce PC sont endommagées. Redémarrer le PC peut aider. Sinon, renommez ce fichier et rouvrez Tutio pour repartir de zéro :",
    damaged_after: "Ce qui a été synchronisé revient quand vous vous connectez.",
};

const DE: Words = Words {
    failed: "Tutio konnte nicht starten.",
    unread: "Es konnte seine Daten auf diesem PC nicht lesen oder speichern. Prüfe, ob auf dem Datenträger noch Platz frei ist, und starte den PC neu.",
    site: "Falls das nicht hilft: tutio.online öffnen, um die neueste Version herunterzuladen? Deine Daten bleiben beim Installieren erhalten.",
    damaged: "Die Daten auf diesem PC sind beschädigt. Ein Neustart des PCs kann helfen. Wenn nicht, benenne diese Datei um und öffne Tutio erneut, um neu anzufangen:",
    damaged_after: "Was synchronisiert war, kommt zurück, wenn du dich anmeldest.",
};

/// For a Windows language id (`GetUserDefaultUILanguage`): its low ten bits are the language,
/// whatever the country. English for one Tutio doesn't speak.
fn words(langid: u16) -> &'static Words {
    match langid & 0x3ff {
        0x07 => &DE,
        0x0a => &ES,
        0x0c => &FR,
        0x16 => &PT,
        _ => &EN,
    }
}

/// The box's text, and whether it asks to open [`SITE`] (Yes and No, instead of OK). `data` is
/// the database, when opening it is what failed; without it the app or its window did (no
/// WebView2, for instance), which has nothing to do with the person's data. The error goes
/// last, as it came: it is for a report.
pub fn start_box(langid: u16, error: &str, data: Option<&Path>) -> (String, bool) {
    let w = words(langid);
    match data {
        None => (format!("{}\n\n{error}", w.failed), false),
        Some(file) if error.starts_with("storage_damaged") => (
            format!(
                "{} {}\n\n{}\n\n{}\n\n{error}",
                w.failed,
                w.damaged,
                file.display(),
                w.damaged_after
            ),
            false,
        ),
        Some(_) => (
            format!("{} {}\n\n{}\n\n{error}", w.failed, w.unread, w.site),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRAZIL: u16 = 0x0416;

    fn box_for(error: &str) -> (String, bool) {
        start_box(BRAZIL, error, Some(Path::new("X:/Tutio/tutio.db")))
    }

    #[test]
    fn the_box_speaks_the_languages_of_the_interface() {
        let first = |langid| start_box(langid, "why", None).0;
        for (langid, start) in [
            (0x0409, "Tutio couldn't start."),
            (BRAZIL, "O Tutio não conseguiu abrir."),
            (0x0816, "O Tutio não conseguiu abrir."), // Portugal
            (0x080a, "Tutio no pudo abrirse."),       // Mexico
            (0x040c, "Tutio n'a pas pu démarrer."),
            (0x0c07, "Tutio konnte nicht starten."), // Austria
            (0x0411, "Tutio couldn't start."),       // Japanese
        ] {
            assert_eq!(first(langid), format!("{start}\n\nwhy"), "{langid:#x}");
        }
    }

    /// Only damaged data is worth starting without: a full disk, or a migration that failed,
    /// left it whole, and a newer version may open it.
    #[test]
    fn only_damaged_data_is_to_be_put_aside() {
        let full = "storage_failed: database or disk is full";
        let (text, asks) = box_for(full);
        assert!(asks && text.contains("tutio.online") && text.ends_with(full));
        assert!(!text.contains("tutio.db"), "{text}");

        let damaged = "storage_damaged: file is not a database";
        let (text, asks) = box_for(damaged);
        assert!(!asks && text.contains("X:/Tutio/tutio.db") && text.ends_with(damaged));

        // The folder couldn't be made: no code, the same advice as a full disk.
        assert!(box_for("Access is denied. (os error 5)").1);
        // No WebView2: neither the disk nor a renamed file has anything to do with it.
        let (text, asks) = start_box(BRAZIL, "no webview", None);
        assert!(!asks && !text.contains("PC"), "{text}");
    }
}
