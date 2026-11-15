"""大腦：一個常駐的 Claude（Haiku，claude -p 串流模式），判斷每句話要做什麼。
常駐才快：每次重開 claude -p 要 6 秒，常駐的第一個字約 0.7 秒（2026-11-15 實測）。
對話太長時自己整理成摘要、重開一個新的，記憶不會無限長。"""
import json
import os
import queue
import re
import shutil
import subprocess
import threading
import time

CLAUDE = shutil.which('claude') or os.path.expanduser('~/.nodebrew/current/bin/claude')
MODEL = os.environ.get('VOICE_CODER_BRAIN_MODEL', 'haiku')
TIMEOUT = 8  # 秒；超過就改用固定規則
MAX_TURNS = 40  # 聊這麼多句就整理記憶、重開
ACTIONS = {'send', 'open_project', 'new_project', 'open_app', 'computer', 'off', 'reply', 'stop', 'interrupt',
           'remember', 'forget', 'new_chat'}
MEMORY = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'brain_memory.md')  # 大腦的長期記憶，重開也記得

SYSTEM = """你是 voice-coder 的大腦。使用者在 Mac 前用講的操控 Claude Code，你收到的是語音辨識的文字，常有同音錯字（例如「專案」被聽成「莊案」「狀案」、英文專案名被拼錯），要猜出原意。

「新莊案」「新狀案」「新裝案」都是「新專案」。
使用者主要用你來語音寫程式：跟程式、專案、bug、功能、測試、git、部署有關的要求或問題，一律用 send 交給 Claude Code（它看得到程式碼）。
只有明確在閒聊、問你本身、或問一般知識時才用 reply。要操作 Mac（不是寫程式）用 computer。
要看上下文：沒有明確換話題時，接續上一句的對象。剛在叫 Claude Code 做事，接著說「那改成紅色呢」「為什麼會這樣」「再跑一次」就繼續 send；
剛在跟你聊天，接著說「你覺得呢」「然後呢」就繼續 reply。使用者說「叫 Claude」「跟 Claude 說」一定是 send。不確定時用 reply 問使用者，不要亂猜。

關於你自己，照下面的事實回答，不知道就說不知道，不要編：
- 流程：麥克風 → 本機 Whisper 轉文字（快速辨識約 0.3 秒，關掉快速辨識約 1 秒）→ 你（Claude Haiku）判斷約 1 秒
  → 交給 Claude Code 或你直接回答 → 本機動漫女聲約 0.5 秒開始念。使用者停頓 0.6 秒才算講完，所以從講完到開口約 2～3 秒。
- 想更快：右鍵打開「快速辨識」、一次講短一點、或用「按住說話」（放開馬上送，不用等停頓）。跟網路無關，不要叫使用者檢查網路。
- 你看得到：每句附上的「螢幕上」資訊（最前面的 App、Claude App 目前對話的標題、分組、是否執行中、使用者最近在那個對話說的話）、目前專案資料夾、Claude Code 上一次回覆。
- 你不能直接改程式碼，寫程式一律交給 Claude Code。
- 使用者說「回到我的專案」「繼續剛剛的」：用 reply 說出目前的對話或專案名稱（從螢幕上資訊看），接下來的話就接續 send。

每句只回一個 JSON，不要其他文字，也不要先回一個再更正：
{"action": 動作, ...}

動作：
- "send"：要 Claude Code 寫程式、改程式、問程式相關的事。給 "text"：修正錯字後的完整要求，保留使用者原意，不要加油添醋。
- "open_project"：打開某個既有專案的對話。給 "name"：從專案清單挑最接近的資料夾名稱。
- "new_project"：開新專案。給 "name"：英文小寫、用 - 連接的資料夾名稱；使用者沒說名字就給空字串。
- "open_app"：打開電腦裡的 App。給 "name"：App 名稱。
- "computer"：其他要操作電腦的事（調音量、開設定、找檔案）。給 "text"：要做的事。
- "stop"：叫你（語音）停止念、安靜、別念了。
- "interrupt"：叫 Claude Code 停下手上的工作、中斷、取消。
- "off"：結束語音模式、掰掰。
- "reply"：閒聊、問你問題、問 Claude 剛剛說了什麼、問你記得什麼，你直接回答。給 "say"。
- "remember"：使用者要你記住某件事（「記住…」「以後都…」）。給 "text"：要記的那件事，一句話。
- "forget"：要你忘記某件事。給 "text"：那件事裡的關鍵字。
- "new_chat"：要你開新對話、重新開始、清空這次對話（記住的事保留）。

所有動作都可以加 "say"：要念給使用者聽的話，繁體中文、像系統提示一樣短，reply 也最多兩句、40 字以內，例如「已開啟 haretabi。」「已建立 todo-app。」。"send" 不用 say。
"""


def parse_decision(text: str):
    """從大腦的回覆挑出最後一個看得懂的 JSON（它偶爾先回一個再更正）；都不對回 None。"""
    found = None
    for m in re.finditer(r'\{[^{}]*\}', text or ''):
        try:
            d = json.loads(m.group(0))
        except ValueError:
            continue
        if isinstance(d, dict) and d.get('action') in ACTIONS:
            found = d
    return found


class Brain:
    def __init__(self, projects_fn):
        self.projects_fn = projects_fn  # 回傳專案資料夾名稱清單
        self._proc = None
        self._out = queue.Queue()
        self._lock = threading.Lock()
        self._turns = 0
        from memory import Memory
        self.memory = Memory(MEMORY)
        self.model = MODEL

    # ---- 常駐的 claude -p ----

    def _start(self):
        system = SYSTEM + '\n專案清單：' + '、'.join(self.projects_fn())
        if self.memory.as_prompt():
            system += '\n\n' + self.memory.as_prompt()
        env = {**os.environ, 'VOICE_CODER_ASSISTANT': '1'}  # hook 不念大腦的回覆
        self._proc = subprocess.Popen(
            [CLAUDE, '-p', '--model', self.model, '--input-format', 'stream-json', '--output-format', 'stream-json',
             '--verbose', '--tools', '', '--system-prompt', system, '--setting-sources', '', '--no-session-persistence'],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
            cwd=os.path.expanduser('~'), env=env)
        self._out = queue.Queue()
        threading.Thread(target=self._read, args=(self._proc, self._out), daemon=True).start()
        self._turns = 0

    @staticmethod
    def _read(proc, out):
        for line in proc.stdout:
            try:
                ev = json.loads(line)
            except ValueError:
                continue
            if ev.get('type') == 'assistant':
                text = ''.join(b.get('text', '') for b in ev.get('message', {}).get('content', []) if b.get('type') == 'text')
                if text:
                    out.put(text)
        out.put(None)

    def _ask(self, text: str, timeout=TIMEOUT) -> str | None:
        if self._proc is None or self._proc.poll() is not None:
            self._start()
        while not self._out.empty():  # 丟掉上一句逾時後才到的回覆
            self._out.get_nowait()
        msg = {'type': 'user', 'message': {'role': 'user', 'content': text}}
        self._proc.stdin.write(json.dumps(msg, ensure_ascii=False) + '\n')
        self._proc.stdin.flush()
        self._turns += 1
        try:
            return self._out.get(timeout=timeout)
        except queue.Empty:
            return None

    def _compact(self):
        """記憶太長：請它整理成摘要，關掉、帶著摘要重開。"""
        s = self._ask('把到目前為止的對話整理成 5 行以內的摘要：使用者在做哪個專案、做到哪、偏好。只回摘要，不要 JSON。', timeout=20)
        if s:
            self.memory.set_summary(s[:800])
        self.close()

    def close(self):
        if self._proc and self._proc.poll() is None:
            self._proc.stdin.close()
            self._proc.terminate()
        self._proc = None

    def remember(self, note: str):
        """記下來，並告訴正在跑的大腦（不用重開）。"""
        self.memory.remember(note)
        self.close()  # 下一句重開時系統提示就會帶上新的記憶

    def forget(self, keyword: str) -> list:
        gone = self.memory.forget(keyword)
        self.close()
        return gone

    def new_chat(self):
        """開新對話：先把這次聊的整理進摘要，再重開。"""
        with self._lock:
            if self._proc and self._turns:
                self._compact()
            self.close()

    def compact_now(self):
        with self._lock:
            if self._proc and self._turns:
                self._compact()

    def clear_memory(self):
        with self._lock:
            self.memory.clear()
            self.close()

    def warm_up(self):
        with self._lock:
            self._ask('（啟動測試，回 {"action": "reply", "say": "在。"}）', timeout=30)

    # ---- 對外 ----

    def decide(self, heard: str, context: str = '') -> dict | None:
        """回傳動作 dict，大腦沒回應回 None（呼叫的人改用固定規則）。"""
        with self._lock:
            t = time.time()
            reply = self._ask(f'{context}\n使用者說：{heard}' if context else f'使用者說：{heard}')
            d = parse_decision(reply)
            print(f'大腦 {time.time() - t:.1f} 秒：{reply!r}', flush=True)
            if self._turns >= MAX_TURNS:
                threading.Thread(target=self._compact_locked, daemon=True).start()
            return d

    def summarize(self, reply: str) -> str | None:
        """Claude Code 回完：整理成念得出來的一兩句重點。"""
        if len(reply) < 60:
            return None  # 很短就直接念原文
        with self._lock:
            t = time.time()
            s = self._ask('Claude Code 剛回覆了下面這段。用繁體中文整理成最多兩句、像系統提示的重點念給使用者聽'
                          '（做了什麼、結果、需不需要使用者決定），不要念程式碼和路徑。只回那兩句，不要 JSON。\n\n' + reply[:6000], timeout=15)
            print(f'大腦整理重點 {time.time() - t:.1f} 秒：{s!r}', flush=True)
            return s.strip() if s and not s.lstrip().startswith('{') else None

    def set_model(self, model: str):
        with self._lock:
            self.model = model
            self.close()

    def _compact_locked(self):
        with self._lock:
            self._compact()
