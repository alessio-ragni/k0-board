"""What is said in the trial of the driving mode, by this Mac's own voices: 16-bit mono at 16 kHz, on
port 4332. GET /<voice>/<words>."""
import http.server, os, subprocess, sys, urllib.parse, wave

folder = sys.argv[1]
os.makedirs(folder, exist_ok=True)
VOICES = {"it": "Alice", "en": "Samantha"}


class Say(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        lang, words = urllib.parse.unquote(self.path[1:]).split("/", 1)
        raw, made = f"{folder}/said.aiff", f"{folder}/said.wav"
        subprocess.run(["say", "-v", VOICES[lang], "-o", raw, words], check=True)
        subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", raw, made], check=True)
        with wave.open(made) as w:
            sound = w.readframes(w.getnframes())
        self.send_response(200)
        self.send_header("content-length", str(len(sound)))
        self.end_headers()
        self.wfile.write(sound)

    def log_message(self, *_):
        pass


http.server.HTTPServer(("127.0.0.1", 4332), Say).serve_forever()
