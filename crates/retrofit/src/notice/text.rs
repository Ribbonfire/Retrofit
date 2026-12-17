//! The notice texts, one per language folder (`crate::language`), with English for any other.
//!
//! The game lays a message out as a plain popup only when it is at most 150 characters long and has no word over 30,
//! so every message stays inside both limits even with the longest version number filled in. The Chinese and
//! Japanese texts put spaces between their clauses for the same reason. No text contains `#`, which MyGUI reads as a
//! colour code or a tag.

use super::Notice;

/// The game's layout rule for a plain popup: at most this many characters, and no word longer than `LONGEST_WORD`.
const MOST_CHARACTERS: usize = 150;
const LONGEST_WORD: usize = 30;

type Messages = [(&'static str, &'static str); 11];

const NOT_SUBSCRIBED: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado porque você não está inscrito nele na Oficina Steam. Inscreva-se nele e reinicie o jogo para ativá-lo.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭， 因为你没有在 Steam 创意工坊订阅它。 请在创意工坊订阅后重启游戏以启用。",
    ),
    (
        "English",
        "Retrofit is off because you are not subscribed to it in the Steam Workshop. Subscribe to it there and restart the game to turn it on.",
    ),
    (
        "French",
        "Retrofit est désactivé car vous n'êtes pas abonné à ce mod sur le Workshop Steam. Abonnez-vous puis relancez le jeu pour l'activer.",
    ),
    (
        "German",
        "Retrofit ist aus, weil du es im Steam-Workshop nicht abonniert hast. Abonniere es dort und starte das Spiel neu, um es einzuschalten.",
    ),
    (
        "Italian",
        "Retrofit è disattivato perché non sei iscritto alla mod nel Workshop di Steam. Iscriviti e riavvia il gioco per attivarlo.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 Steam ワークショップでサブスクライブされていません。 ワークショップでサブスクライブしてから、 ゲームを再起動すると有効になります。",
    ),
    (
        "Korean",
        "Steam 창작마당에서 Retrofit을 구독하지 않아 꺼져 있습니다. 창작마당에서 구독한 뒤 게임을 다시 시작하면 켜집니다.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony, bo nie subskrybujesz go w Warsztacie Steam. Zasubskrybuj go tam i uruchom grę ponownie, aby go włączyć.",
    ),
    (
        "Russian",
        "Retrofit выключен, потому что вы не подписаны на него в Мастерской Steam. Подпишитесь на него там и перезапустите игру, чтобы включить.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado porque no estás suscrito a él en el Workshop de Steam. Suscríbete allí y reinicia el juego para activarlo.",
    ),
];

const REFUSED: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: a cópia dele na Steam está danificada. Cancele a inscrição na Oficina Steam, inscreva-se de novo e reinicie o jogo.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： Steam 上的副本已损坏。 请在 Steam 创意工坊取消订阅， 然后重新订阅并重启游戏。",
    ),
    (
        "English",
        "Retrofit is off: Steam's copy of it is damaged. Unsubscribe from it in the Steam Workshop, subscribe again and restart the game.",
    ),
    (
        "French",
        "Retrofit est désactivé : sa copie Steam est endommagée. Désabonnez-vous dans le Workshop Steam, réabonnez-vous et relancez le jeu.",
    ),
    (
        "German",
        "Retrofit ist aus: Seine Kopie bei Steam ist beschädigt. Beende das Abo im Steam-Workshop, abonniere es erneut und starte das Spiel neu.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: la sua copia su Steam è danneggiata. Annulla l'iscrizione nel Workshop di Steam, iscriviti di nuovo e riavvia il gioco.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 Steam のコピーが破損しています。 Steam ワークショップでサブスクライブを解除し、 もう一度サブスクライブしてから ゲームを再起動してください。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. Steam의 사본이 손상되었습니다. Steam 창작마당에서 구독을 취소하고 다시 구독한 뒤 게임을 다시 시작하세요.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: jego kopia w Steam jest uszkodzona. Anuluj subskrypcję w Warsztacie Steam, zasubskrybuj go ponownie i uruchom grę.",
    ),
    (
        "Russian",
        "Retrofit выключен: его копия в Steam повреждена. Отпишитесь от него в Мастерской Steam, подпишитесь снова и перезапустите игру.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: su copia de Steam está dañada. Cancela la suscripción en el Workshop de Steam, suscríbete de nuevo y reinicia el juego.",
    ),
];

const FAULT_OFF: Messages = [
    (
        "Brazilian",
        r"O Retrofit se desligou após um erro no próprio código. Para religá-lo, abra Retrofit\{version} em DLLModules e apague retrofit.crash.",
    ),
    (
        "Chinese",
        r"Retrofit 因自身代码出错已自动关闭。 删除 DLLModules 中 Retrofit\{version} 里的 retrofit.crash 即可重新启用。",
    ),
    (
        "English",
        r"Retrofit turned itself off after an error in its own code. To turn it on again, open Retrofit\{version} in DLLModules and delete retrofit.crash.",
    ),
    (
        "French",
        r"Retrofit s'est désactivé après une erreur dans son code. Pour le réactiver, ouvrez Retrofit\{version} dans DLLModules et supprimez retrofit.crash.",
    ),
    (
        "German",
        r"Retrofit hat sich nach einem Fehler im eigenen Code abgeschaltet. Zum Einschalten öffne Retrofit\{version} in DLLModules und lösche retrofit.crash.",
    ),
    (
        "Italian",
        r"Retrofit si è disattivato dopo un errore nel proprio codice. Per riattivarlo, apri Retrofit\{version} in DLLModules ed elimina retrofit.crash.",
    ),
    (
        "Japanese",
        r"Retrofit は自身のコードのエラーで 自動的に無効になりました。 DLLModules 内の Retrofit\{version} の retrofit.crash を 削除すると有効に戻ります。",
    ),
    (
        "Korean",
        r"Retrofit이 자체 코드 오류로 스스로 꺼졌습니다. 다시 켜려면 DLLModules 안의 Retrofit\{version} 폴더에서 retrofit.crash를 삭제하세요.",
    ),
    (
        "Polish",
        r"Retrofit wyłączył się po błędzie we własnym kodzie. Aby go włączyć, otwórz Retrofit\{version} w DLLModules i usuń retrofit.crash.",
    ),
    (
        "Russian",
        r"Retrofit выключился после ошибки в своём коде. Чтобы включить его, откройте Retrofit\{version} в DLLModules и удалите retrofit.crash.",
    ),
    (
        "Spanish",
        r"Retrofit se desactivó tras un error en su propio código. Para reactivarlo, abre Retrofit\{version} en DLLModules y borra retrofit.crash.",
    ),
];

const NEW_GAME: Messages = [
    (
        "Brazilian",
        "Esta versão do jogo é nova para o Retrofit, então a principal aceleração da física fica desligada até o Retrofit ser atualizado.",
    ),
    (
        "Chinese",
        "Retrofit 尚未适配此游戏版本， 主要的物理加速已关闭， 待 Retrofit 更新后恢复。",
    ),
    (
        "English",
        "This game version is new to Retrofit, so its main physics speed-up is off until Retrofit is updated.",
    ),
    (
        "French",
        "Cette version du jeu est nouvelle pour Retrofit : sa principale accélération physique reste coupée jusqu'à la mise à jour de Retrofit.",
    ),
    (
        "German",
        "Diese Spielversion ist für Retrofit neu, daher ist seine wichtigste Physik-Beschleunigung aus, bis Retrofit aktualisiert wird.",
    ),
    (
        "Italian",
        "Questa versione del gioco è nuova per Retrofit, quindi la sua accelerazione principale della fisica è spenta finché Retrofit non viene aggiornato.",
    ),
    (
        "Japanese",
        "このバージョンのゲームには Retrofit がまだ対応していないため、 主な物理の高速化は無効です。 Retrofit の更新後に有効になります。",
    ),
    (
        "Korean",
        "Retrofit이 아직 이 게임 버전을 지원하지 않아 주요 물리 가속이 꺼져 있습니다. Retrofit이 업데이트되면 다시 켜집니다.",
    ),
    (
        "Polish",
        "Ta wersja gry jest nowa dla Retrofit, więc jego główne przyspieszenie fizyki jest wyłączone do czasu aktualizacji Retrofit.",
    ),
    (
        "Russian",
        "Retrofit ещё не поддерживает эту версию игры, поэтому его основное ускорение физики выключено до обновления Retrofit.",
    ),
    (
        "Spanish",
        "Esta versión del juego es nueva para Retrofit, así que su principal aceleración de la física está desactivada hasta que Retrofit se actualice.",
    ),
];

const ANOTHER_MOD: Messages = [
    (
        "Brazilian",
        "A principal aceleração da física do Retrofit está desligada: outro mod já altera a mesma parte do jogo. Remova esse mod para ativá-la.",
    ),
    (
        "Chinese",
        "Retrofit 的主要物理加速已关闭： 另一个模组已经修改了游戏的同一部分。 移除该模组即可启用。",
    ),
    (
        "English",
        "Retrofit's main physics speed-up is off: another mod already changes the same part of the game. Remove that mod to turn it on.",
    ),
    (
        "French",
        "La principale accélération physique de Retrofit est coupée : un autre mod modifie déjà la même partie du jeu. Retirez ce mod pour l'activer.",
    ),
    (
        "German",
        "Die wichtigste Physik-Beschleunigung von Retrofit ist aus: Ein anderer Mod ändert schon denselben Teil des Spiels. Entferne ihn, um sie einzuschalten.",
    ),
    (
        "Italian",
        "L'accelerazione principale della fisica di Retrofit è spenta: un'altra mod modifica già la stessa parte del gioco. Rimuovila per attivarla.",
    ),
    (
        "Japanese",
        "Retrofit の主な物理の高速化は無効です。 別の MOD が ゲームの同じ部分を すでに変更しています。 その MOD を外すと 有効になります。",
    ),
    (
        "Korean",
        "다른 모드가 게임의 같은 부분을 이미 바꾸고 있어 Retrofit의 주요 물리 가속이 꺼져 있습니다. 그 모드를 제거하면 켜집니다.",
    ),
    (
        "Polish",
        "Główne przyspieszenie fizyki Retrofit jest wyłączone: inny mod zmienia już tę samą część gry. Usuń ten mod, aby je włączyć.",
    ),
    (
        "Russian",
        "Основное ускорение физики Retrofit выключено: другой мод уже меняет ту же часть игры. Удалите этот мод, чтобы его включить.",
    ),
    (
        "Spanish",
        "La principal aceleración de la física de Retrofit está desactivada: otro mod ya cambia la misma parte del juego. Quita ese mod para activarla.",
    ),
];

const UPDATED: Messages = [
    (
        "Brazilian",
        "O Retrofit foi atualizado para {to}. Se não funcionar neste PC, o Retrofit volta sozinho à versão anterior.",
    ),
    (
        "Chinese",
        "Retrofit 已更新到 {to}。 如果在这台电脑上无法正常工作， Retrofit 会自动退回上一个版本。",
    ),
    (
        "English",
        "Retrofit was updated to {to}. If it does not work on this PC, Retrofit goes back to the previous version by itself.",
    ),
    (
        "French",
        "Retrofit a été mis à jour vers la version {to}. S'il ne fonctionne pas sur ce PC, Retrofit reviendra de lui-même à la version précédente.",
    ),
    (
        "German",
        "Retrofit wurde auf {to} aktualisiert. Läuft es auf diesem PC nicht, kehrt Retrofit von selbst zur vorherigen Version zurück.",
    ),
    (
        "Italian",
        "Retrofit è stato aggiornato alla {to}. Se non funziona su questo PC, Retrofit torna da solo alla versione precedente.",
    ),
    (
        "Japanese",
        "Retrofit は {to} に更新されました。 この PC で動作しない場合、 Retrofit は 自動的に前のバージョンに戻ります。",
    ),
    (
        "Korean",
        "Retrofit이 {to} 버전으로 업데이트되었습니다. 이 PC에서 작동하지 않으면 스스로 이전 버전으로 돌아갑니다.",
    ),
    (
        "Polish",
        "Retrofit został zaktualizowany do wersji {to}. Jeśli nie działa na tym PC, Retrofit sam wróci do poprzedniej wersji.",
    ),
    (
        "Russian",
        "Retrofit обновлён до {to}. Если он не заработает на этом ПК, Retrofit сам вернётся к предыдущей версии.",
    ),
    (
        "Spanish",
        "Retrofit se actualizó a {to}. Si no funciona en este PC, Retrofit vuelve solo a la versión anterior.",
    ),
];

const GAVE_WAY: Messages = [
    (
        "Brazilian",
        "O Retrofit {failed} não funcionou neste PC, então o Retrofit voltou para {running} e não tentará {failed} de novo.",
    ),
    (
        "Chinese",
        "Retrofit {failed} 在这台电脑上无法正常工作， Retrofit 已退回 {running}， 不会再尝试 {failed}。",
    ),
    (
        "English",
        "Retrofit {failed} did not work on this PC, so Retrofit went back to {running} and will not try {failed} again.",
    ),
    (
        "French",
        "Retrofit {failed} n'a pas fonctionné sur ce PC : Retrofit est revenu à {running} et ne réessaiera pas {failed}.",
    ),
    (
        "German",
        "Retrofit {failed} lief auf diesem PC nicht, daher ist Retrofit zu {running} zurückgekehrt und versucht {failed} nicht erneut.",
    ),
    (
        "Italian",
        "Retrofit {failed} non ha funzionato su questo PC, quindi Retrofit è tornato alla {running} e non riproverà la {failed}.",
    ),
    (
        "Japanese",
        "Retrofit {failed} は この PC で動作しなかったため、 Retrofit は {running} に戻りました。 {failed} は再試行しません。",
    ),
    (
        "Korean",
        "Retrofit {failed} 버전이 이 PC에서 작동하지 않아 {running} 버전으로 돌아갔습니다. {failed} 버전은 다시 시도하지 않습니다.",
    ),
    (
        "Polish",
        "Retrofit {failed} nie działał na tym PC, więc Retrofit wrócił do wersji {running} i nie uruchomi już {failed}.",
    ),
    (
        "Russian",
        "Retrofit {failed} не заработал на этом ПК, поэтому Retrofit вернулся к {running} и больше не будет пробовать {failed}.",
    ),
    (
        "Spanish",
        "Retrofit {failed} no funcionó en este PC, así que Retrofit volvió a {running} y no volverá a probar {failed}.",
    ),
];

const STALLED: Messages = [
    (
        "Brazilian",
        "O Retrofit {failed} não funcionou neste PC, então o Retrofit voltou para {running}. Para tentar de novo, clique em RETRY UPDATE neste menu.",
    ),
    (
        "Chinese",
        "Retrofit {failed} 在这台电脑上无法正常工作， Retrofit 已退回 {running}。 如需重试， 请点击此菜单中的 RETRY UPDATE。",
    ),
    (
        "English",
        "Retrofit {failed} did not work on this PC, so Retrofit went back to {running}. To try it again, press RETRY UPDATE in this menu.",
    ),
    (
        "French",
        "Retrofit {failed} n'a pas fonctionné sur ce PC : retour à {running}. Pour réessayer, cliquez sur RETRY UPDATE dans ce menu.",
    ),
    (
        "German",
        "Retrofit {failed} lief auf diesem PC nicht, daher läuft wieder {running}. Für einen neuen Versuch klicke in diesem Menü auf RETRY UPDATE.",
    ),
    (
        "Italian",
        "Retrofit {failed} non ha funzionato su questo PC, quindi Retrofit è tornato alla {running}. Per riprovare, premi RETRY UPDATE in questo menu.",
    ),
    (
        "Japanese",
        "Retrofit {failed} は この PC で動作しなかったため、 {running} に戻りました。 もう一度試すには、 このメニューの RETRY UPDATE を押してください。",
    ),
    (
        "Korean",
        "Retrofit {failed} 버전이 이 PC에서 작동하지 않아 {running} 버전으로 돌아갔습니다. 다시 시도하려면 이 메뉴에서 RETRY UPDATE를 누르세요.",
    ),
    (
        "Polish",
        "Retrofit {failed} nie działał na tym PC, więc wrócił do wersji {running}. Aby spróbować ponownie, naciśnij RETRY UPDATE w tym menu.",
    ),
    (
        "Russian",
        "Retrofit {failed} не заработал на этом ПК, поэтому вернулся к {running}. Чтобы попробовать снова, нажмите RETRY UPDATE в этом меню.",
    ),
    (
        "Spanish",
        "Retrofit {failed} no funcionó en este PC, así que volvió a {running}. Para probarlo otra vez, pulsa RETRY UPDATE en este menú.",
    ),
];

const RETRYING: Messages = [
    (
        "Brazilian",
        "O Retrofit {version} será iniciado de novo quando você reiniciar o jogo. Se não funcionar, o Retrofit volta sozinho para {running}.",
    ),
    (
        "Chinese",
        "重启游戏后将再次启动 Retrofit {version}。 如果仍无法正常工作， Retrofit 会自动退回 {running}。",
    ),
    (
        "English",
        "Retrofit {version} will be started again when you restart the game. If it does not work, Retrofit goes back to {running} by itself.",
    ),
    (
        "French",
        "Retrofit {version} sera relancé au redémarrage du jeu. S'il ne fonctionne pas, Retrofit revient de lui-même à {running}.",
    ),
    (
        "German",
        "Retrofit {version} wird beim Neustart des Spiels erneut gestartet. Läuft es nicht, kehrt Retrofit von selbst zu {running} zurück.",
    ),
    (
        "Italian",
        "Retrofit {version} verrà avviato di nuovo al riavvio del gioco. Se non funziona, Retrofit torna da solo alla {running}.",
    ),
    (
        "Japanese",
        "ゲームを再起動すると、 Retrofit {version} を もう一度起動します。 動作しない場合は、 自動的に {running} に戻ります。",
    ),
    (
        "Korean",
        "게임을 다시 시작하면 Retrofit {version} 버전이 다시 실행됩니다. 작동하지 않으면 스스로 {running} 버전으로 돌아갑니다.",
    ),
    (
        "Polish",
        "Retrofit {version} uruchomi się znowu po ponownym uruchomieniu gry. Jeśli nie zadziała, Retrofit sam wróci do wersji {running}.",
    ),
    (
        "Russian",
        "Retrofit {version} запустится снова после перезапуска игры. Если он не заработает, Retrofit сам вернётся к {running}.",
    ),
    (
        "Spanish",
        "Retrofit {version} se iniciará otra vez al reiniciar el juego. Si no funciona, Retrofit vuelve solo a {running}.",
    ),
];

const NOT_RETRIED: Messages = [
    (
        "Brazilian",
        "Não foi possível preparar o Retrofit {version} para uma nova tentativa. Verifique o espaço em disco ou execute o instalador do Retrofit.",
    ),
    (
        "Chinese",
        "无法准备再次启动 Retrofit {version}。 请检查磁盘空间， 或运行 Retrofit 安装程序。",
    ),
    (
        "English",
        "Retrofit {version} could not be set to start again. Check that the disk has room, or run the Retrofit setup.",
    ),
    (
        "French",
        "Impossible de préparer un nouvel essai de Retrofit {version}. Vérifiez l'espace disque ou lancez l'installateur Retrofit.",
    ),
    (
        "German",
        "Retrofit {version} konnte nicht für einen neuen Start vorbereitet werden. Prüfe den Speicherplatz oder starte das Retrofit-Setup.",
    ),
    (
        "Italian",
        "Non è stato possibile preparare un nuovo avvio di Retrofit {version}. Controlla lo spazio su disco o avvia l'installer di Retrofit.",
    ),
    (
        "Japanese",
        "Retrofit {version} を もう一度起動する準備ができませんでした。 ディスクの空き容量を確認するか、 Retrofit セットアップを実行してください。",
    ),
    (
        "Korean",
        "Retrofit {version} 버전을 다시 실행하도록 준비하지 못했습니다. 디스크 공간을 확인하거나 Retrofit 설치 프로그램을 실행하세요.",
    ),
    (
        "Polish",
        "Nie udało się przygotować ponownego uruchomienia Retrofit {version}. Sprawdź miejsce na dysku lub uruchom instalator Retrofit.",
    ),
    (
        "Russian",
        "Не удалось подготовить новый запуск Retrofit {version}. Проверьте место на диске или запустите установщик Retrofit.",
    ),
    (
        "Spanish",
        "No se pudo preparar otro intento de Retrofit {version}. Comprueba el espacio en disco o ejecuta el instalador de Retrofit.",
    ),
];

const DOWNLOADED: Messages = [
    (
        "Brazilian",
        "O Retrofit {version} foi lançado e já está baixado. A atualização vale depois que você reiniciar o jogo.",
    ),
    (
        "Chinese",
        "Retrofit {version} 已发布并已下载， 重启游戏后生效。",
    ),
    (
        "English",
        "Retrofit {version} is out and already downloaded. It takes effect after you restart the game.",
    ),
    (
        "French",
        "Retrofit {version} est sorti et déjà téléchargé. La mise à jour prendra effet au redémarrage du jeu.",
    ),
    (
        "German",
        "Retrofit {version} ist erschienen und schon heruntergeladen. Das Update wirkt nach einem Neustart des Spiels.",
    ),
    (
        "Italian",
        "Retrofit {version} è uscito ed è già scaricato. L'aggiornamento avrà effetto al riavvio del gioco.",
    ),
    (
        "Japanese",
        "Retrofit {version} が公開され、 ダウンロード済みです。 ゲームを再起動すると適用されます。",
    ),
    (
        "Korean",
        "Retrofit {version} 버전이 나와 이미 다운로드되었습니다. 게임을 다시 시작하면 적용됩니다.",
    ),
    (
        "Polish",
        "Wyszedł Retrofit {version} i jest już pobrany. Aktualizacja zadziała po ponownym uruchomieniu gry.",
    ),
    (
        "Russian",
        "Вышел Retrofit {version}, он уже загружен. Обновление применится после перезапуска игры.",
    ),
    (
        "Spanish",
        "Salió Retrofit {version} y ya está descargado. La actualización se aplicará al reiniciar el juego.",
    ),
];

const NEEDS_SETUP: Messages = [
    (
        "Brazilian",
        "Saiu o Retrofit {version}, mas ele precisa de um novo instalador do Retrofit. Até lá, o Retrofit {running} continua funcionando.",
    ),
    (
        "Chinese",
        "Retrofit {version} 已发布， 但需要新的 Retrofit 安装程序才能安装。 在此之前 Retrofit {running} 继续工作。",
    ),
    (
        "English",
        "Retrofit {version} is out, but it needs a new Retrofit setup to install. Until then Retrofit {running} keeps working.",
    ),
    (
        "French",
        "Retrofit {version} est sorti, mais il faut un nouvel installateur Retrofit. D'ici là, Retrofit {running} continue de fonctionner.",
    ),
    (
        "German",
        "Retrofit {version} ist erschienen, braucht aber ein neues Retrofit-Setup. Bis dahin läuft Retrofit {running} weiter.",
    ),
    (
        "Italian",
        "Retrofit {version} è uscito, ma serve un nuovo installer di Retrofit. Fino ad allora Retrofit {running} continua a funzionare.",
    ),
    (
        "Japanese",
        "Retrofit {version} が公開されましたが、 新しい Retrofit セットアップが必要です。 それまでは Retrofit {running} が動作します。",
    ),
    (
        "Korean",
        "Retrofit {version} 버전이 나왔지만 새 Retrofit 설치 프로그램이 필요합니다. 그때까지 Retrofit {running} 버전이 계속 작동합니다.",
    ),
    (
        "Polish",
        "Wyszedł Retrofit {version}, ale potrzebny jest nowy instalator Retrofit. Do tego czasu działa Retrofit {running}.",
    ),
    (
        "Russian",
        "Вышел Retrofit {version}, но для него нужен новый установщик Retrofit. До тех пор работает Retrofit {running}.",
    ),
    (
        "Spanish",
        "Salió Retrofit {version}, pero necesita un nuevo instalador de Retrofit. Mientras tanto, Retrofit {running} sigue funcionando.",
    ),
];

const STEAM_BEHIND: Messages = [
    (
        "Brazilian",
        "O Steam não baixou a atualização do Retrofit. Reinicie o Steam; se não resolver, cancele a inscrição no Retrofit na Oficina e inscreva-se de novo.",
    ),
    (
        "Chinese",
        "Steam 尚未下载 Retrofit 的更新。 请重启 Steam； 如果无效， 请在创意工坊取消订阅 Retrofit 后重新订阅。",
    ),
    (
        "English",
        "Steam has not downloaded the Retrofit update. Restart Steam; if that does not help, unsubscribe from Retrofit in the Workshop and subscribe again.",
    ),
    (
        "French",
        "Steam n'a pas téléchargé la mise à jour de Retrofit. Relancez Steam ; sinon, désabonnez-vous de Retrofit sur le Workshop puis réabonnez-vous.",
    ),
    (
        "German",
        "Steam hat das Retrofit-Update nicht heruntergeladen. Starte Steam neu; hilft das nicht, kündige das Abo von Retrofit im Workshop und abonniere es neu.",
    ),
    (
        "Italian",
        "Steam non ha scaricato l'aggiornamento di Retrofit. Riavvia Steam; se non basta, annulla l'iscrizione a Retrofit nel Workshop e iscriviti di nuovo.",
    ),
    (
        "Japanese",
        "Steam が Retrofit の更新をダウンロードしていません。 Steam を再起動してください。 直らない場合は、 ワークショップで Retrofit のサブスクライブを解除して、 再度サブスクライブしてください。",
    ),
    (
        "Korean",
        "Steam이 Retrofit 업데이트를 다운로드하지 않았습니다. Steam을 다시 시작하고, 그래도 안 되면 창작마당에서 Retrofit 구독을 취소한 뒤 다시 구독하세요.",
    ),
    (
        "Polish",
        "Steam nie pobrał aktualizacji Retrofit. Uruchom Steam ponownie; jeśli to nie pomoże, anuluj subskrypcję Retrofit w Warsztacie i zasubskrybuj go znowu.",
    ),
    (
        "Russian",
        "Steam не загрузил обновление Retrofit. Перезапустите Steam; если не поможет, отпишитесь от Retrofit в Мастерской и подпишитесь снова.",
    ),
    (
        "Spanish",
        "Steam no descargó la actualización de Retrofit. Reinicia Steam; si no basta, cancela la suscripción a Retrofit en el Workshop y vuelve a suscribirte.",
    ),
];

/// `NEEDS_SETUP` phrased for the YES/NO popup, whose YES opens Retrofit's page with the new setup.
const NEEDS_SETUP_PAGE: Messages = [
    (
        "Brazilian",
        "Saiu o Retrofit {version}, mas ele precisa de um novo instalador. Até lá, o Retrofit {running} continua funcionando. Abrir a página do Retrofit?",
    ),
    (
        "Chinese",
        "Retrofit {version} 已发布， 但需要新的 Retrofit 安装程序才能安装。 在此之前 Retrofit {running} 继续工作。 打开 Retrofit 的页面吗？",
    ),
    (
        "English",
        "Retrofit {version} is out, but it needs a new Retrofit setup to install. Until then Retrofit {running} keeps working. Open Retrofit's page?",
    ),
    (
        "French",
        "Retrofit {version} est sorti, mais il faut un nouvel installateur. D'ici là, Retrofit {running} fonctionne toujours. Ouvrir la page de Retrofit ?",
    ),
    (
        "German",
        "Retrofit {version} ist erschienen, braucht aber ein neues Setup. Bis dahin läuft Retrofit {running} weiter. Retrofit-Seite öffnen?",
    ),
    (
        "Italian",
        "Retrofit {version} è uscito, ma serve un nuovo installer. Fino ad allora Retrofit {running} continua a funzionare. Aprire la pagina di Retrofit?",
    ),
    (
        "Japanese",
        "Retrofit {version} が公開されましたが、 新しいセットアップが必要です。 それまでは Retrofit {running} が動作します。 Retrofit のページを開きますか？",
    ),
    (
        "Korean",
        "Retrofit {version} 버전이 나왔지만 새 설치 프로그램이 필요합니다. 그때까지 Retrofit {running} 버전이 계속 작동합니다. Retrofit 페이지를 여시겠습니까?",
    ),
    (
        "Polish",
        "Wyszedł Retrofit {version}, ale potrzebny jest nowy instalator. Do tego czasu działa Retrofit {running}. Otworzyć stronę Retrofit?",
    ),
    (
        "Russian",
        "Вышел Retrofit {version}, но для него нужен новый установщик. До тех пор работает Retrofit {running}. Открыть страницу Retrofit?",
    ),
    (
        "Spanish",
        "Salió Retrofit {version}, pero necesita un nuevo instalador. Mientras tanto, Retrofit {running} sigue funcionando. ¿Abrir la página de Retrofit?",
    ),
];

const NO_TESTER: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: o registro desta versão de teste falta ou foi alterado. Execute de novo o instalador que você recebeu.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： 此测试版的记录缺失或已被更改。 请重新运行你收到的安装程序。",
    ),
    (
        "English",
        "Retrofit is off: this test build's record of whom it is for is missing or was changed. Run the setup you were given again.",
    ),
    (
        "French",
        "Retrofit est désactivé : l'enregistrement de cette version de test manque ou a été modifié. Relancez l'installateur reçu.",
    ),
    (
        "German",
        "Retrofit ist aus: Der Eintrag dieser Testversion fehlt oder wurde geändert. Führe das Setup, das du bekommen hast, erneut aus.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: il registro di questa versione di prova manca o è stato modificato. Esegui di nuovo l'installer ricevuto.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 このテスト版の記録がないか、 変更されています。 受け取ったセットアップをもう一度実行してください。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. 이 테스트 빌드의 기록이 없거나 변경되었습니다. 받은 설치 프로그램을 다시 실행하세요.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: brakuje zapisu tej wersji testowej albo go zmieniono. Uruchom ponownie otrzymany instalator.",
    ),
    (
        "Russian",
        "Retrofit выключен: запись этой тестовой сборки отсутствует или изменена. Запустите заново установщик, который вам дали.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: falta el registro de esta versión de prueba o fue cambiado. Ejecuta de nuevo el instalador recibido.",
    ),
];

const OTHER_ACCOUNT: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: esta versão de teste foi feita para outra conta Steam. Peça a quem a deu a você uma versão sua.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： 此测试版是为另一个 Steam 账户制作的。 请向提供者索取属于你的版本。",
    ),
    (
        "English",
        "Retrofit is off: this test build was made for another Steam account. Ask the one who gave it to you for a build of your own.",
    ),
    (
        "French",
        "Retrofit est désactivé : cette version de test a été faite pour un autre compte Steam. Demandez-en une à votre nom.",
    ),
    (
        "German",
        "Retrofit ist aus: Diese Testversion ist für ein anderes Steam-Konto gemacht. Bitte die Person, die sie dir gab, um eine eigene.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: questa versione di prova è per un altro account Steam. Chiedi a chi te l'ha data una versione tua.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 このテスト版は別の Steam アカウント用です。 渡してくれた人に自分用の版を頼んでください。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. 이 테스트 빌드는 다른 Steam 계정용입니다. 준 사람에게 본인용 빌드를 요청하세요.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: ta wersja testowa jest dla innego konta Steam. Poproś osobę, która ci ją dała, o wersję dla ciebie.",
    ),
    (
        "Russian",
        "Retrofit выключен: эта тестовая сборка сделана для другого аккаунта Steam. Попросите того, кто её дал, о сборке для вас.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: esta versión de prueba es para otra cuenta de Steam. Pide a quien te la dio una versión para ti.",
    ),
];

const STEAM_NOT_VALVE: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: os arquivos da Steam usados pelo jogo não são os da Valve. Verifique os arquivos do jogo na Steam e reinicie.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： 此游戏使用的 Steam 文件不是 Valve 原版。 请在 Steam 中验证游戏文件并重新启动。",
    ),
    (
        "English",
        "Retrofit is off: the Steam files this game runs with are not Valve's own. Verify the game's files in Steam and restart it.",
    ),
    (
        "French",
        "Retrofit est désactivé : les fichiers Steam du jeu ne sont pas ceux de Valve. Vérifiez les fichiers du jeu dans Steam et relancez-le.",
    ),
    (
        "German",
        "Retrofit ist aus: Die Steam-Dateien des Spiels sind nicht die von Valve. Überprüfe die Spieldateien in Steam und starte neu.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: i file Steam del gioco non sono quelli di Valve. Verifica i file del gioco su Steam e riavvialo.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 このゲームの Steam ファイルは Valve の純正品ではありません。 Steam でゲームファイルを検証し、 再起動してください。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. 이 게임의 Steam 파일이 Valve 정품이 아닙니다. Steam에서 게임 파일을 검사한 뒤 다시 시작하세요.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: pliki Steam gry nie są oryginalnymi plikami Valve. Zweryfikuj pliki gry w Steam i uruchom ją ponownie.",
    ),
    (
        "Russian",
        "Retrofit выключен: файлы Steam этой игры не от Valve. Проверьте целостность файлов игры в Steam и перезапустите её.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: los archivos de Steam del juego no son los de Valve. Verifica los archivos del juego en Steam y reinícialo.",
    ),
];

const NOT_LISTED: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: o autor não liberou esta versão de teste para a sua conta Steam. Ele volta a ligar quando a conta for adicionada.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： 作者尚未为你的 Steam 账户启用此测试版。 账户被加入后会重新启用。",
    ),
    (
        "English",
        "Retrofit is off: its author has not enabled this test build for your Steam account. It turns on again once your account is added.",
    ),
    (
        "French",
        "Retrofit est désactivé : son auteur n'a pas activé cette version de test pour votre compte Steam. Il revient dès que le compte est ajouté.",
    ),
    (
        "German",
        "Retrofit ist aus: Der Autor hat diese Testversion für dein Steam-Konto nicht freigegeben. Es geht wieder an, sobald es hinzugefügt ist.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: l'autore non ha abilitato questa versione di prova per il tuo account Steam. Torna attivo quando viene aggiunto.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 作者がこのテスト版をあなたの Steam アカウントで有効にしていません。 アカウントが追加されると再び有効になります。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. 작성자가 이 테스트 빌드를 당신의 Steam 계정에 허용하지 않았습니다. 계정이 추가되면 다시 켜집니다.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: autor nie włączył tej wersji testowej dla twojego konta Steam. Włączy się znowu, gdy konto zostanie dodane.",
    ),
    (
        "Russian",
        "Retrofit выключен: автор не открыл эту тестовую сборку для вашего аккаунта Steam. Он снова включится, когда аккаунт добавят.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: su autor no habilitó esta versión de prueba para tu cuenta de Steam. Se activará cuando la agregue.",
    ),
];

const PREDECESSOR: Messages = [
    (
        "Brazilian",
        "O Retrofit está desligado: o VSRCore, sua versão antiga, ainda está na pasta DLLModules do jogo. Rode o instalador do Retrofit para removê-lo.",
    ),
    (
        "Chinese",
        "Retrofit 已关闭： 旧版 VSRCore 仍在游戏的 DLLModules 文件夹中。 请运行 Retrofit 安装程序将其移除。",
    ),
    (
        "English",
        "Retrofit is off: VSRCore, its old version, is still in the game's DLLModules folder. Run the Retrofit setup to remove it.",
    ),
    (
        "French",
        "Retrofit est désactivé : VSRCore, son ancienne version, est encore dans le dossier DLLModules du jeu. Lancez l'installateur de Retrofit.",
    ),
    (
        "German",
        "Retrofit ist aus: VSRCore, die alte Version, liegt noch im DLLModules-Ordner des Spiels. Starte das Retrofit-Setup, um sie zu entfernen.",
    ),
    (
        "Italian",
        "Retrofit è disattivato: la vecchia versione VSRCore è ancora nella cartella DLLModules. Avvia l'installer di Retrofit per rimuoverla.",
    ),
    (
        "Japanese",
        "Retrofit は無効です。 旧版の VSRCore がゲームの DLLModules フォルダーに残っています。 Retrofit のセットアップを実行して削除してください。",
    ),
    (
        "Korean",
        "Retrofit이 꺼져 있습니다. 이전 버전인 VSRCore가 게임의 DLLModules 폴더에 남아 있습니다. Retrofit 설치 프로그램을 실행해 제거하세요.",
    ),
    (
        "Polish",
        "Retrofit jest wyłączony: stara wersja, VSRCore, wciąż jest w folderze DLLModules gry. Uruchom instalator Retrofit, aby ją usunąć.",
    ),
    (
        "Russian",
        "Retrofit выключен: старая версия, VSRCore, всё ещё в папке DLLModules игры. Запустите установщик Retrofit, чтобы её удалить.",
    ),
    (
        "Spanish",
        "Retrofit está desactivado: VSRCore, su versión antigua, sigue en la carpeta DLLModules del juego. Ejecuta el instalador de Retrofit.",
    ),
];

/// The in-world alert line for a downloaded update. No `\`: the game reads it with the next character as a line
/// break.
const DOWNLOADED_LINE: Messages = [
    (
        "Brazilian",
        "Retrofit {version} baixado, vale depois de reiniciar o jogo.",
    ),
    ("Chinese", "Retrofit {version} 已下载，重启游戏后生效。"),
    (
        "English",
        "Retrofit {version} downloaded, applies after a restart.",
    ),
    (
        "French",
        "Retrofit {version} téléchargé, actif après un redémarrage.",
    ),
    (
        "German",
        "Retrofit {version} heruntergeladen, wirkt nach einem Neustart.",
    ),
    (
        "Italian",
        "Retrofit {version} scaricato, attivo dopo il riavvio.",
    ),
    (
        "Japanese",
        "Retrofit {version} ダウンロード済み。再起動で適用されます。",
    ),
    (
        "Korean",
        "Retrofit {version} 다운로드 완료. 다시 시작하면 적용됩니다.",
    ),
    (
        "Polish",
        "Retrofit {version} pobrany, zadziała po restarcie gry.",
    ),
    (
        "Russian",
        "Retrofit {version} загружен, применится после перезапуска.",
    ),
    (
        "Spanish",
        "Retrofit {version} descargado, se aplicará al reiniciar.",
    ),
];

/// The game's alert is one line of a text box half the screen wide, cut off where it runs out. The game's own longest
/// alerts, 84 characters in German and 35 wide characters (70 columns) in Japanese, show whole, so a line under both,
/// with a wide character counting as two columns, shows whole too. Measured from `Hud_MainHud.layout` and the
/// language folders' `InterfaceTags.txt`.
const MOST_ALERT_COLUMNS: usize = 64;

/// The notice's alert line in the language folder `language` (English for any other), with its version filled in.
/// Only a downloaded update has one.
pub(super) fn alert_line(notice: Notice, language: Option<&str>) -> Option<String> {
    let Notice::Downloaded { version } = notice else {
        return None;
    };
    Some(template(&DOWNLOADED_LINE, language).replace("{version}", &version.to_string()))
}

/// Whether the game's alert shows `line` whole.
pub(super) fn fits_alert(line: &str) -> bool {
    columns(line) <= MOST_ALERT_COLUMNS
}

// Display width of `text`: two columns for an East Asian wide character, one for any other.
fn columns(text: &str) -> usize {
    text.chars()
        .map(|character| match character {
            '\u{1100}'..='\u{115f}'
            | '\u{2e80}'..='\u{a4cf}'
            | '\u{ac00}'..='\u{d7a3}'
            | '\u{f900}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe4f}'
            | '\u{ff00}'..='\u{ff60}'
            | '\u{ffe0}'..='\u{ffe6}' => 2,
            _ => 1,
        })
        .sum()
}

/// The notice's text in the language folder `language` (English for any other), with its versions filled in.
pub(super) fn fill(notice: Notice, language: Option<&str>) -> String {
    written(notice, template(messages(notice), language))
}

/// The notice's text for the YES/NO popup that offers to open Retrofit's page, in the language folder `language`
/// (English for any other). Only a notice whose subject is on that page has one. The game's own YES/NO messages run
/// past 150 characters (up to 223, in French), so the plain popup's limits (`fits`) are safe for them too.
pub(super) fn fill_question(notice: Notice, language: Option<&str>) -> Option<String> {
    Some(written(
        notice,
        template(question_messages(notice)?, language),
    ))
}

/// The notices that ask: those about a released version, so the page has what the player goes there for.
const fn question_messages(notice: Notice) -> Option<&'static Messages> {
    match notice {
        Notice::NeedsSetup { .. } => Some(&NEEDS_SETUP_PAGE),
        _ => None,
    }
}

fn written(notice: Notice, template: &str) -> String {
    match notice {
        Notice::FaultOff { version }
        | Notice::Downloaded { version }
        | Notice::NotRetried { version } => template.replace("{version}", &version.to_string()),
        Notice::Updated { to } => template.replace("{to}", &to.to_string()),
        Notice::GaveWay { failed, running } | Notice::Stalled { failed, running } => template
            .replace("{failed}", &failed.to_string())
            .replace("{running}", &running.to_string()),
        Notice::NeedsSetup { version, running } | Notice::Retrying { version, running } => template
            .replace("{version}", &version.to_string())
            .replace("{running}", &running.to_string()),
        Notice::NotSubscribed
        | Notice::Refused
        | Notice::NoTester
        | Notice::OtherAccount
        | Notice::SteamNotValve
        | Notice::NotListed
        | Notice::Predecessor
        | Notice::NewGame
        | Notice::AnotherMod
        | Notice::SteamBehind => template.to_owned(),
    }
}

/// Whether the game lays `text` out as a plain popup.
pub(super) fn fits(text: &str) -> bool {
    text.chars().count() <= MOST_CHARACTERS
        && text
            .split(' ')
            .all(|word| word.chars().count() <= LONGEST_WORD)
}

const fn messages(notice: Notice) -> &'static Messages {
    match notice {
        Notice::NotSubscribed => &NOT_SUBSCRIBED,
        Notice::Refused => &REFUSED,
        Notice::NoTester => &NO_TESTER,
        Notice::OtherAccount => &OTHER_ACCOUNT,
        Notice::SteamNotValve => &STEAM_NOT_VALVE,
        Notice::NotListed => &NOT_LISTED,
        Notice::Predecessor => &PREDECESSOR,
        Notice::FaultOff { .. } => &FAULT_OFF,
        Notice::NewGame => &NEW_GAME,
        Notice::AnotherMod => &ANOTHER_MOD,
        Notice::Updated { .. } => &UPDATED,
        Notice::GaveWay { .. } => &GAVE_WAY,
        Notice::Stalled { .. } => &STALLED,
        Notice::Retrying { .. } => &RETRYING,
        Notice::NotRetried { .. } => &NOT_RETRIED,
        Notice::Downloaded { .. } => &DOWNLOADED,
        Notice::NeedsSetup { .. } => &NEEDS_SETUP,
        Notice::SteamBehind => &STEAM_BEHIND,
    }
}

fn template(messages: &'static Messages, language: Option<&str>) -> &'static str {
    let of = |wanted: Option<&str>| {
        messages
            .iter()
            .find(|(name, _)| Some(*name) == wanted)
            .map(|(_, message)| *message)
    };
    of(language)
        .or_else(|| of(Some("English")))
        .expect("every table has English")
}

#[cfg(test)]
mod tests {
    use retrofit_update::version::Version;

    use super::*;
    use crate::notice::RETRY_BUTTON;

    // Real versions are far shorter; the texts are held to three digits per part.
    const LONGEST_VERSION: Version = Version {
        major: 999,
        minor: 999,
        patch: 999,
    };

    fn every_notice() -> [Notice; 18] {
        [
            Notice::NotSubscribed,
            Notice::Refused,
            Notice::NoTester,
            Notice::OtherAccount,
            Notice::SteamNotValve,
            Notice::NotListed,
            Notice::Predecessor,
            Notice::FaultOff {
                version: LONGEST_VERSION,
            },
            Notice::NewGame,
            Notice::AnotherMod,
            Notice::Updated {
                to: LONGEST_VERSION,
            },
            Notice::GaveWay {
                failed: LONGEST_VERSION,
                running: LONGEST_VERSION,
            },
            Notice::Stalled {
                failed: LONGEST_VERSION,
                running: LONGEST_VERSION,
            },
            Notice::Retrying {
                version: LONGEST_VERSION,
                running: LONGEST_VERSION,
            },
            Notice::NotRetried {
                version: LONGEST_VERSION,
            },
            Notice::Downloaded {
                version: LONGEST_VERSION,
            },
            Notice::NeedsSetup {
                version: LONGEST_VERSION,
                running: LONGEST_VERSION,
            },
            Notice::SteamBehind,
        ]
    }

    #[test]
    fn every_message_fits_the_plain_popup_with_the_longest_versions_and_names_retrofit() {
        for notice in every_notice() {
            for (language, _) in messages(notice) {
                let text = fill(notice, Some(language));
                assert!(
                    text.chars().count() <= MOST_CHARACTERS,
                    "{notice:?} {language}: {} characters",
                    text.chars().count()
                );
                for word in text.split(' ') {
                    assert!(
                        word.chars().count() <= LONGEST_WORD,
                        "{notice:?} {language}: \"{word}\" is {} characters",
                        word.chars().count()
                    );
                }
                assert!(fits(&text), "{notice:?} {language}");
                assert!(text.contains("Retrofit"), "{notice:?} {language}");
                assert!(
                    !text.contains(['#', '{', '}', '\0']),
                    "{notice:?} {language}"
                );
            }
        }
    }

    #[test]
    fn a_notice_about_a_version_that_is_out_asks_in_every_language_within_the_popup_rule() {
        let asking: Vec<Notice> = every_notice()
            .into_iter()
            .filter(|&notice| question_messages(notice).is_some())
            .collect();
        assert_eq!(
            asking,
            [Notice::NeedsSetup {
                version: LONGEST_VERSION,
                running: LONGEST_VERSION,
            }]
        );
        for notice in asking {
            for (language, _) in messages(notice) {
                let text = fill_question(notice, Some(language)).expect("a question");
                assert!(fits(&text), "{notice:?} {language}: {text}");
                assert!(text.contains("Retrofit"), "{notice:?} {language}");
                assert!(text.contains("999.999.999"), "{notice:?} {language}");
                assert!(text.ends_with(['?', '？']), "{notice:?} {language}");
                assert!(
                    !text.contains(['#', '{', '}', '\0']),
                    "{notice:?} {language}"
                );
            }
        }
        assert_eq!(fill_question(Notice::NewGame, Some("English")), None);
    }

    #[test]
    fn the_workshop_notices_name_steam_and_the_versioned_ones_their_versions() {
        let version = Version {
            major: 0,
            minor: 4,
            patch: 2,
        };
        let running = Version {
            major: 0,
            minor: 4,
            patch: 1,
        };
        for (language, _) in NOT_SUBSCRIBED {
            assert!(fill(Notice::NotSubscribed, Some(language)).contains("Steam"));
            assert!(fill(Notice::Refused, Some(language)).contains("Steam"));
            assert!(fill(Notice::OtherAccount, Some(language)).contains("Steam"));
            assert!(fill(Notice::SteamNotValve, Some(language)).contains("Valve"));
            assert!(fill(Notice::NotListed, Some(language)).contains("Steam"));
            assert!(fill(Notice::SteamBehind, Some(language)).contains("Steam"));
            let predecessor = fill(Notice::Predecessor, Some(language));
            assert!(
                predecessor.contains("VSRCore") && predecessor.contains("DLLModules"),
                "{language}"
            );
            assert!(
                fill(Notice::FaultOff { version }, Some(language)).contains(r"Retrofit\0.4.2"),
                "{language}"
            );
            assert!(
                fill(Notice::Updated { to: version }, Some(language)).contains("0.4.2"),
                "{language}"
            );
            assert!(
                fill(Notice::Downloaded { version }, Some(language)).contains("0.4.2"),
                "{language}"
            );
            let gave_way = fill(
                Notice::GaveWay {
                    failed: version,
                    running,
                },
                Some(language),
            );
            assert_eq!(gave_way.matches("0.4.2").count(), 2, "{language}");
            assert_eq!(gave_way.matches("0.4.1").count(), 1, "{language}");
            let button = RETRY_BUTTON.to_str().expect("ASCII");
            let stalled = fill(
                Notice::Stalled {
                    failed: version,
                    running,
                },
                Some(language),
            );
            for (words, times) in [("0.4.2", 1), ("0.4.1", 1), (button, 1)] {
                assert_eq!(stalled.matches(words).count(), times, "{language}: {words}");
            }
            let retrying = fill(Notice::Retrying { version, running }, Some(language));
            assert_eq!(retrying.matches("0.4.2").count(), 1, "{language}");
            assert_eq!(retrying.matches("0.4.1").count(), 1, "{language}");
            let not_retried = fill(Notice::NotRetried { version }, Some(language));
            assert!(not_retried.contains("0.4.2"), "{language}");
            let needs_setup = fill(Notice::NeedsSetup { version, running }, Some(language));
            assert_eq!(needs_setup.matches("0.4.2").count(), 1, "{language}");
            assert_eq!(needs_setup.matches("0.4.1").count(), 1, "{language}");
        }
        assert_eq!(
            fill(Notice::NeedsSetup { version, running }, Some("English")),
            "Retrofit 0.4.2 is out, but it needs a new Retrofit setup to install. Until then Retrofit 0.4.1 keeps \
             working."
        );
    }

    #[test]
    fn each_table_has_every_language_folder_once_and_any_other_reads_english() {
        let folders: Vec<&str> = NOT_SUBSCRIBED.iter().map(|(name, _)| *name).collect();
        let mut sorted = folders.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(folders, sorted, "one message per folder");
        for notice in every_notice() {
            let names: Vec<&str> = messages(notice).iter().map(|(name, _)| *name).collect();
            assert_eq!(names, folders, "{notice:?}");
            assert_eq!(
                fill(notice, Some("Ukrainian")),
                fill(notice, Some("English"))
            );
            assert_eq!(fill(notice, None), fill(notice, Some("English")));
            assert_eq!(
                fill(notice, Some("german")),
                fill(notice, Some("English")),
                "the folder names are capitalised"
            );
        }
        assert!(fill(Notice::NotSubscribed, Some("Russian")).starts_with("Retrofit выключен"));
    }

    #[test]
    fn every_alert_line_fits_the_games_line_with_the_longest_version_and_only_a_download_has_one() {
        let longest = Notice::Downloaded {
            version: LONGEST_VERSION,
        };
        let folders: Vec<&str> = NOT_SUBSCRIBED.iter().map(|(name, _)| *name).collect();
        let lines: Vec<&str> = DOWNLOADED_LINE.iter().map(|(name, _)| *name).collect();
        assert_eq!(lines, folders, "one line per folder");
        for language in folders {
            let line = alert_line(longest, Some(language)).expect("a download has a line");
            assert!(fits_alert(&line), "{language}: {} columns", columns(&line));
            assert!(line.contains("Retrofit 999.999.999"), "{language}");
            assert!(
                !line.contains(['#', '{', '}', '\\', '\n', '\0']),
                "{language}"
            );
        }
        for notice in every_notice() {
            assert_eq!(
                alert_line(notice, Some("English")).is_some(),
                matches!(notice, Notice::Downloaded { .. }),
                "{notice:?}"
            );
        }
        let version = Version {
            major: 0,
            minor: 4,
            patch: 2,
        };
        assert_eq!(
            alert_line(Notice::Downloaded { version }, Some("English")).as_deref(),
            Some("Retrofit 0.4.2 downloaded, applies after a restart.")
        );
        assert_eq!(
            alert_line(Notice::Downloaded { version }, Some("Ukrainian")),
            alert_line(Notice::Downloaded { version }, Some("English"))
        );
    }

    #[test]
    fn a_wide_character_takes_two_columns_and_a_line_past_the_columns_does_not_fit() {
        assert_eq!(columns("Retrofit 0.4.2"), 14);
        assert_eq!(columns("已下载，重启。"), 14);
        assert_eq!(columns("ダウンロード"), 12);
        assert_eq!(columns("다운로드 완료"), 13);
        assert_eq!(columns("загружен"), 8);
        assert!(fits_alert(&"a".repeat(64)));
        assert!(!fits_alert(&"a".repeat(65)));
        assert!(fits_alert(&"已".repeat(32)));
        assert!(!fits_alert(&"已".repeat(33)));
    }

    #[test]
    fn a_message_past_the_popups_limits_does_not_fit() {
        assert!(fits(&"a ".repeat(75)));
        assert!(!fits(&"a ".repeat(76)));
        assert!(fits(&"a".repeat(30)));
        assert!(!fits(&"a".repeat(31)));
    }
}
