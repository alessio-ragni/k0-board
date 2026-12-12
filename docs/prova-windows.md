# Provare K0 Desk su Windows

Servono cinque minuti, e un account Claude tuo con un piano a pagamento.

## Prima

1. Installa Claude Code: apri PowerShell, incolla la riga qui sotto e premi Invio.

**irm https://claude.ai/install.ps1 | iex**

2. Nella stessa finestra scrivi **claude**, premi Invio e fai l'accesso con il tuo account. Poi chiudila.

## La prova

1. Fai doppio clic su **k0-desk.exe**. Windows può dire «Il PC è stato protetto»: premi **Ulteriori informazioni** e poi **Esegui comunque**. Succede perché il programma non è ancora firmato.
2. Si apre una finestra che dice che k0 non è acceso su questo computer. È giusto così.
3. Premi **Open a folder…** e scegli una cartella vuota, creata apposta per la prova.
4. Scrivi «Fammi una domanda con due opzioni, poi crea un file prova.md con la mia risposta» e premi Invio.
5. Quando compare la domanda scegli una risposta e premi **Answer**. Se chiede un permesso premi **Allow**. Se presenta un piano premi **Go, edits allowed**.
6. A destra, sotto **Files**, deve comparire **prova.md**: cliccalo, si deve aprire.
7. Copia un'immagine, incollala nella casella con Ctrl+V e chiedi cosa c'è dentro.
8. Premi **Open in a terminal**: la stessa conversazione deve riaprirsi in una finestra nera.

## Cosa raccontare ad Alessio

- Fino a che punto sei arrivata o arrivato.
- Se qualcosa è lento, sfocato, tagliato o scritto male, con una foto dello schermo.
- Che versione di Windows usi: tasto Windows, scrivi **winver**, Invio.

Per togliere tutto: cancella **k0-desk.exe** e la cartella **%LOCALAPPDATA%\k0-desk**.
