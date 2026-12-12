# Piano — K0 Desk diventa k0: tutto in Rust, una sola finestra, una sola repo

> K0 Desk era il nome di lavoro della nuova app: dalla 1.0.0 si chiama soltanto k0. Il piano resta
> com'era stato scritto.

## TLDR
K0 Desk diventa l'unico k0. È una sola finestra a tutto schermo che contiene la board, le sessioni sulle linguette, i file e le impostazioni. È riscritto da zero in Rust con le stesse funzioni di oggi, sopra lo stesso database. Il vecchio k0 resta acceso finché questo non è pronto, poi lo spegniamo.

## Decisioni prese

### Architettura e passaggio
- Il motore della board si riscrive tutto in Rust da subito: si riparte da zero, ma con le stesse funzioni di k0, comprese quelle che scoprirò strada facendo.
- Anche la board si rifà in Rust, disegnata come le finestre di sessione: niente pagine web dentro la app.
- Il database delle storie resta esattamente lo stesso, sia quello sul Mac sia il cloud.
- Si parte dal «punto zero»: copio tutto quello che fa k0, e quando è pronto ti dico io quando spegnere il vecchio k0 per partire da questo.
- Le skill k0 devono continuare a funzionare come oggi.
- Il vecchio k0 e K0 Desk non girano mai insieme: uno alla volta.
- Anche il sito k0-board.com si sposta in questa repo; il suo aggiornamento lo vediamo dopo.
- Per ora pacchetto npm, sito e cloud restano dove sono e come sono; quando K0 Desk è sicuro si sostituisce tutto e si va in stealth per un po'.
- La barra dei menu, le notifiche e i modi Sleep/Away/Nerd/Driving entrano dentro K0 Desk.
- Anche Dictate entra in K0 Desk, ma continua a dettare in qualsiasi applicazione del Mac; funziona solo se K0 Desk è installato.

### Finestra e navigazione
- Una sola finestra, apribile a tutto schermo: board, sessioni, file e impostazioni stanno tutti lì dentro, senza popup né finestre separate.
- In alto ci sono le linguette: ⌘0 è sempre la board, fissa.
- ⌘1…⌘5 sono le sessioni: prima quelle che hanno bisogno di te, poi le ultime usate; il numero di ciascuna cambia ogni volta in base a questo ordine.
- ⌘K apre sempre la ricerca.
- Tutta l'interfaccia è in inglese.

### Barra della sessione
- La barra in alto prende per intero il colore dello stato della sessione, non solo la pastiglia.
- A destra della barra c'è un pulsante per ciascuna di queste cose: l'effort (visibile e cambiabile), il modello (cambiabile) e i modi.
- Ogni modo, passandoci sopra, spiega in una riga cosa fa.
- I bottoni Commit e Push spariscono.
- Dopo Verify e Done restano come bottoni le skill usate di recente in quel progetto (per esempio /branch-commit-push, /release), diverse da repo a repo.

### Domande, piani e risposte
- Quando rispondi a una domanda di Claude, dopo il clic si passa da sola alla domanda successiva, senza dover scorrere.
- Se mentre scegli un'opzione scrivi anche un testo tuo, il riquadro si colora di giallo per far vedere che stai aggiungendo qualcosa, e a Claude arrivano sia la scelta sia il testo.

- Mentre Claude lavora deve sempre essere chiaro che è vivo e sta pensando, e non bloccato: serve un segnale che si muove, con il tempo trascorso e cosa sta facendo in quel momento.

### File
- Il pannello File mostra solo i file modificati nella sessione.
- Cliccando un file si apre dentro K0 Desk, a metà schermo accanto alla conversazione, con la possibilità di allargarlo a tutto schermo.

### Impostazioni
- Le impostazioni si aprono dentro la finestra (⌘,): tema chiaro, scuro o come il Mac, font e grandezza.
- ⌘+ e ⌘− ingrandiscono e rimpiccioliscono il testo ovunque.
- Ogni impostazione deve potersi cambiare anche chiedendolo a Claude: se scrivi «metti il tema scuro» o «font più grande», Claude capisce che è una cosa di k0 e la applica.

---
## Context

K0 Desk (questa repo, Rust + GPUI) oggi è solo una finestra per le sessioni di Claude Code. Parla via HTTP con la board k0 (`~/k0`), che è un server Node scritto a mano su `node:sqlite` più una pagina web, due app Swift, il cloud Supabase e il sito. Alessio vuole lavorare da una sola repo, con una sola app nativa e minimalista. k0-desk ha dimostrato che la strada funziona, quindi diventa il nuovo k0.

Stato di oggi (dall'analisi):
- k0-desk: `engine/` (processo Claude in stream-json, `wire.rs`, `history.rs`, `board.rs` client HTTP verso 4319), `app/` (GPUI: `desk.rs` finestre, `session_view.rs` header/messaggi/Files, `launcher.rs` lista ⌘0, `look.rs` colori, `asks.rs` card domande/piani, `link.rs` canale desk).
- k0: `server/index.js` (API su 127.0.0.1:4319, 2369 righe), `server/db.js` (schema in `docs/database.md`), `server/mirror.js` (copia leggibile in `<repo>/.k0/`), `server/cloud.js` + `sync.js` (outbox → Supabase), `server/watcher.js` (legge `~/.claude/sessions` e i jsonl), `platform/` (Terminal via AppleScript), `web/` (~9k righe: board, arrows, list, finder, files, markdown, PDF), `menubar/K0MenuBar.swift`, `dictate/K0Dictate.swift`, `site/`, `supabase/`, `.claude/skills/k0-*`.

## Approccio

Il lavoro è un'epica, da tagliare in storie sulla board (via `/k0-epic` o `/k0-split`). L'ordine è pensato per avere qualcosa di usabile presto.

1. **Contratto da rispettare**: estrarre dal codice Node l'elenco completo delle rotte `/api/*` (forma di richieste e risposte), lo schema SQLite e il formato di `.k0/`, e farne un documento in `docs/`. Le skill dipendono da quello, che diventa il test di accettazione del motore Rust.
2. **Nuovo crate `core`** (Rust, accanto a `engine`): accesso a `~/.k0/k0.db` con `rusqlite` e lo stesso schema, più le regole su stati, chiavi K, decisioni, round, check, frecce (cicli rifiutati), next-step e mirror `.k0/`. Test confrontati con il comportamento di k0.
3. **Server API in Rust** su `127.0.0.1:4319`, stesse rotte, dentro K0 Desk. All'avvio, se il vecchio k0 è acceso, lo ferma (via launchd) e lo segnala; alla chiusura lo lascia riavviabile. Le skill restano invariate.
4. **Watcher sessioni**: porting di `watcher.js` (pid, `/clear`, rename). Le sessioni girano nella app (`engine`), non più in Terminal; resta "Open in a terminal" come uscita.
5. **Finestra unica con linguette**: rifare `desk.rs` attorno a una sola finestra con barra linguette disegnata in proprio (titolo colorato per stato), ⌘0 board, ⌘1…⌘5 ordinate per urgenza, poi recenza, ⌘K ricerca, a tutto schermo.
6. **Barra sessione**: pulsanti a destra per effort, modello e modi (con tooltip), Verify/Done più le skill recenti per progetto, senza Commit/Push.
7. **Domande**: avanzamento automatico alla domanda successiva; testo libero con bordo giallo, inviato insieme alla scelta (`asks.rs`).
8. **Board nativa**: colonne per repo, post-it con colori di stato, epiche, frecce (disegno, flip, rimozione, trascinamento su una repo), zoom e pan, Kanban/List, filtri sugli stati, flag e sole, segno git, globo dei dev server.
9. **File**: visore interno a metà o a tutto schermo (markdown impaginato, codice colorato, export PDF).
10. **Impostazioni**: schermata interna, `~/.k0-desk/settings.json`, ⌘+ e ⌘−, tema Terminale scuro; API `/api/settings` più una skill `k0-settings` perché Claude possa cambiarle.
11. **Integrati**: menubar (icona di stato, notifiche, modi di alimentazione con caffeinate/pmset) e Dictate (tasto Control globale, motori Apple/Whisper) dentro la app.
12. **Resto della board**: Changelog, What's New, Usage, import delle sessioni, cloud sync (stesso Supabase e stesso protocollo outbox), pulizia degli inattivi.
13. **Sito**: copiare `site/` e `supabase/` nella repo, senza toccarli.
14. **Punto zero**: quando la lista di parità è tutta verde, avviso Alessio di spegnere il vecchio k0.

Riuso: `engine/src/board.rs` diventa client interno; `look.rs` per i colori di stato; `launcher.rs` come base della ricerca ⌘K; `conversation.rs` per l'elenco dei file modificati; `wire.rs` per `set_permission_mode` e il cambio di modello.

**Costo**: nessun nuovo servizio a pagamento. Lo stesso Supabase (piano attuale, pagato da Alessio) e i job `claude -p` per Changelog e What's New sull'abbonamento Claude. Nessuna `ANTHROPIC_API_KEY`.

## Punti ancora aperti (da chiarire nelle storie, non bloccanti)
- Windows e Linux: per ora solo Mac? Elena aveva l'exe di prova.
- Conferma che i «posti» di cui parlavi siano i post-it: nel codice non esistono posizioni libere.

## Verifica
- `cargo test` su `core`, `engine` e `app`; test di contratto che chiamano ogni rotta `/api/*` sul server Rust e sul vecchio Node con lo stesso database copiato, e confrontano le risposte.
- Le skill `/k0-story`, `/k0-plan`, `/k0-done` e `/k0-arrows` eseguite contro K0 Desk su una storia di prova.
- Test della finestra headless (`app/tests/window.rs`) per linguette, ⌘0/⌘1/⌘K, ⌘+/⌘−, avanzamento delle domande, testo giallo.
- Prova a mano: board a tutto schermo, doppio clic su un post-it che apre la linguetta, cambio di effort e modello dalla barra.
