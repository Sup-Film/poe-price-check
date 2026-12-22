---------------------------- MODULE LeaguePrices ----------------------------
(* โมเดลของ "ลีกกับราคา" ใน poe_price/repository.py และ poe_price/app.py

   หนึ่ง action ในไฟล์นี้ = หนึ่งช่วงที่ thread อื่นแทรกไม่ได้ในโค้ดจริง:
     - ช่วงที่ถือ PriceRepository._lock หนึ่งครั้ง
     - queue.put หนึ่งครั้ง
     - งานหนึ่งชิ้นบน Tk thread. รวมเป็นก้อนเดียวได้เพราะ config, _view และ _action
       มีแต่ Tk thread ที่แตะ และงานหนึ่งชิ้นแตะ repo.league ไม่เกินครั้งเดียว

   _last_good กับ _snapshot ถูกเปลี่ยนพร้อมกันใต้ lock เดียวเสมอ จึงใช้ตัวแปรเดียว (prices) *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Ended,         \* ลีกที่จบแล้ว = ลีกที่ตั้งไว้ตอนเปิดโปรแกรม
  Current,       \* ลีกที่ LeagueIndex.successor(Ended) คืนมา
  Other,         \* ลีกอื่นที่ยังเปิดอยู่ ผู้ใช้เลือกเองได้
  Types,         \* หมวดราคา
  Workers,       \* thread ดึงราคา
  MaxSaves,      \* จำนวนครั้งที่ผู้ใช้เปลี่ยนลีกใน Settings
  MaxExtra,      \* จำนวนการดึงซ้ำ (auto-refresh หรือปุ่มดึงราคาใหม่)
  MaxShows,      \* จำนวนครั้งที่กด F9 / Ctrl+C
  None,          \* ค่าว่าง (model value: ไม่เท่ากับค่าอื่นใด)
  Mutant         \* "none" หรือชื่อจุดที่จงใจทำพัง (ดูว่า property จับได้จริง)

Leagues == {Ended, Current, Other}
Successor(l) == IF l = Ended THEN Current ELSE None

VARIABLES
  repoLeague,    \* PriceRepository._league
  cfgLeague,     \* App.config.league = ลีกที่หน้า Settings แสดง
  prices,        \* หมวด -> [league, ticket] ของข้อมูลที่ใช้อยู่ หรือ None
  started, published,
  worker,        \* thread -> [pc, old, new, league, ticket]
  queue,         \* App.queue (เฉพาะข้อความที่เกี่ยวกับลีก/ราคา)
  action,        \* App._action
  view,          \* None หรือ [rows |-> ลีกของราคาทุกตัวที่โชว์อยู่]
  scan,          \* worker ของ F9: [pc, token, rows]; pc # "idle" = App._busy
  form,          \* None หรือ ลีกที่หน้า Settings แสดงตอนเปิด
  chosen,        \* ลีกที่ผู้ใช้เลือกเองครั้งล่าสุด (มีไว้ตรวจเท่านั้น ไม่มีในโค้ด)
  saves, extras, shows

vars == <<repoLeague, cfgLeague, prices, started, published, worker, queue,
          action, view, scan, form, chosen, saves, extras, shows>>
repoVars == <<repoLeague, prices>>
tkVars == <<cfgLeague, action, view, form, chosen>>
counters == <<saves, extras, shows>>

IdleWorker == [pc |-> "idle", old |-> None, new |-> None, league |-> None, ticket |-> 0]
IdleScan == [pc |-> "idle", token |-> 0, rows |-> {}]
NoPrices == [t \in Types |-> None]

Init ==
  /\ repoLeague = Ended /\ cfgLeague = Ended
  /\ prices = NoPrices /\ started = 0 /\ published = 0
  \* App.run -> _initial_fetch
  /\ worker = [i \in Workers |-> IF i = 1 THEN [IdleWorker EXCEPT !.pc = "sync"] ELSE IdleWorker]
  /\ queue = <<>> /\ action = 0 /\ view = None /\ scan = IdleScan /\ form = None /\ chosen = Ended
  /\ saves = 0 /\ extras = 0 /\ shows = 0

(* ---- ส่วนที่ใช้ซ้ำ ---- *)

\* setter ของ PriceRepository.league: ลีกเปลี่ยน = ล้างราคาใน lock เดียวกัน
SetRepoLeague(l) ==
  IF l = repoLeague THEN UNCHANGED repoVars
  ELSE /\ repoLeague' = l
       /\ prices' = IF Mutant = "keep_prices" THEN prices ELSE NoPrices

StartWorker(pc) ==
  \E i \in Workers :
    /\ worker[i].pc = "idle"
    /\ \A j \in Workers : j < i => worker[j].pc # "idle"
    /\ worker' = [worker EXCEPT ![i] = [IdleWorker EXCEPT !.pc = pc]]

HasMessage(kind) == \E k \in 1..Len(queue) : queue[k].kind = kind

LeaguesIn(ts) == {prices[t].league : t \in {t \in ts : prices[t] # None}}

(* ---- thread ดึงราคา: App._fetch_prices ---- *)

\* _sync_leagues: fetch_league_index ล้มเหลว หรืออ่าน repo.league แล้วหาลีกถัดไป
SyncRead(i) ==
  /\ worker[i].pc = "sync"
  /\ \/ worker' = [worker EXCEPT ![i].pc = "begin"]
     \/ LET new == Successor(repoLeague) IN
        worker' = IF new = None THEN [worker EXCEPT ![i].pc = "begin"]
                  ELSE [worker EXCEPT ![i].pc = "notify", ![i].old = repoLeague, ![i].new = new]
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, counters>>

\* _fetch_prices: queue.put(("league_switched", ...)) แล้วจบ thread. ไม่เขียน repo.league เอง
SyncNotify(i) ==
  /\ worker[i].pc = "notify"
  /\ queue' = Append(queue, [kind |-> "switched", old |-> worker[i].old, new |-> worker[i].new])
  /\ worker' = [worker EXCEPT ![i] = IdleWorker]
  /\ IF Mutant = "worker_switches" THEN SetRepoLeague(worker[i].new) ELSE UNCHANGED repoVars
  /\ UNCHANGED <<started, published, scan, tkVars, counters>>

\* PriceRepository.fetch: lock ช่วงแรก (จำลีก + รับเลขลำดับ)
FetchBegin(i) ==
  /\ worker[i].pc = "begin"
  /\ started' = started + 1
  /\ worker' = [worker EXCEPT ![i].pc = "net", ![i].league = repoLeague, ![i].ticket = started + 1]
  /\ UNCHANGED <<repoVars, published, queue, scan, tkVars, counters>>

\* PriceRepository.fetch: lock ช่วงหลัง. ok = หมวดที่ poe.ninja ตอบสำเร็จ
FetchEnd(i) ==
  LET me == worker[i]
      stale == \/ me.league # repoLeague /\ Mutant # "accept_old_league"
               \/ me.ticket < published /\ Mutant # "accept_late_fetch"
  IN
  /\ me.pc = "net"
  /\ worker' = [worker EXCEPT ![i] = IdleWorker]
  /\ IF stale THEN UNCHANGED <<prices, published>>
     ELSE /\ published' = me.ticket
          /\ \E ok \in SUBSET Types :
               prices' = [t \in Types |-> IF t \in ok THEN [league |-> me.league, ticket |-> me.ticket]
                                          ELSE prices[t]]
  /\ UNCHANGED <<repoLeague, started, queue, scan, tkVars, counters>>

\* PriceRepository._tick (ไม่เช็คลีก) หรือปุ่มดึงราคาใหม่ -> _refetch (เช็คลีก)
ExtraFetch ==
  /\ extras < MaxExtra /\ extras' = extras + 1
  /\ StartWorker("begin") \/ StartWorker("sync")
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, saves, shows>>

(* ---- Tk thread ---- *)

\* ปุ่ม Settings (F8): ผ่าน queue จึงเปิดหลังข้อความที่มาก่อนเสมอ
PressSettings ==
  /\ saves < MaxSaves /\ form = None /\ ~HasMessage("settings")
  /\ queue' = Append(queue, [kind |-> "settings"])
  /\ UNCHANGED <<repoVars, started, published, worker, scan, tkVars, counters>>

\* App._apply_settings เมื่อ "league" อยู่ใน new (ฟอร์มส่งเฉพาะค่าที่ต่างจากตอนเปิด)
SaveLeague(l) ==
  /\ form # None /\ l # form
  /\ cfgLeague' = l /\ SetRepoLeague(l) /\ chosen' = l
  /\ action' = action + 1 /\ view' = None /\ form' = None
  /\ StartWorker("sync")
  /\ saves' = saves + 1
  /\ UNCHANGED <<started, published, queue, scan, extras, shows>>

\* App._toggle (F9): โชว์อยู่ = ซ่อน, ไม่งั้นเริ่มสแกน
PressScan ==
  /\ \/ /\ view # None
        /\ view' = None /\ action' = action + 1
        /\ UNCHANGED <<scan, shows>>
     \/ /\ view = None /\ scan.pc = "idle" /\ shows < MaxShows
        /\ shows' = shows + 1 /\ action' = action + 1
        /\ scan' = [pc |-> "line1", token |-> action + 1, rows |-> {}]
        /\ UNCHANGED view
  /\ UNCHANGED <<repoVars, started, published, worker, queue, cfgLeague, form, chosen, saves, extras>>

\* App._on_clipboard (Ctrl+C): อ่าน snapshot ครั้งเดียวแล้วโชว์ทันที
CopyItem ==
  /\ shows < MaxShows /\ shows' = shows + 1
  /\ action' = action + 1
  /\ \E t \in Types : view' = [rows |-> LeaguesIn({t})]
  /\ UNCHANGED <<repoVars, started, published, worker, queue, scan, cfgLeague, form, chosen, saves, extras>>

\* App._scan_once -> scan_lines: repo.match อ่าน snapshot ใหม่ทุกบรรทัด
ScanLine ==
  /\ scan.pc \in {"line1", "line2"}
  /\ \E t \in Types :
       scan' = [scan EXCEPT !.pc = IF scan.pc = "line1" THEN "line2" ELSE "put",
                            !.rows = @ \cup LeaguesIn({t})]
  /\ UNCHANGED <<repoVars, started, published, worker, queue, tkVars, counters>>

ScanPut ==
  /\ scan.pc = "put"
  /\ queue' = Append(queue, [kind |-> "show", token |-> scan.token, rows |-> scan.rows])
  /\ scan' = IdleScan
  /\ UNCHANGED <<repoVars, started, published, worker, tkVars, counters>>

\* App._poll -> _handle: หยิบข้อความแรกใน queue
HandleMessage ==
  /\ queue # <<>> /\ queue' = Tail(queue)
  /\ LET m == Head(queue) IN
     CASE m.kind = "settings" ->
            /\ form' = cfgLeague
            /\ UNCHANGED <<repoVars, worker, cfgLeague, action, view>>
       [] m.kind = "show" ->
            /\ view' = IF m.token = action \/ Mutant = "ignore_token" THEN [rows |-> m.rows] ELSE view
            /\ UNCHANGED <<repoVars, worker, cfgLeague, action, form>>
       [] m.kind = "switched" ->  \* App._switch_league
            LET moved == repoLeague = m.old \/ Mutant = "overwrite_choice" IN
            /\ IF moved
               THEN /\ SetRepoLeague(m.new) /\ cfgLeague' = m.new
                    /\ IF Mutant = "keep_labels" THEN UNCHANGED <<view, action>>
                       ELSE view' = None /\ action' = action + 1
                    /\ StartWorker("begin")
               ELSE StartWorker("sync") /\ UNCHANGED <<repoVars, cfgLeague, view, action>>
            /\ UNCHANGED form
  /\ UNCHANGED <<started, published, scan, chosen, counters>>

Next ==
  \/ \E i \in Workers : SyncRead(i) \/ SyncNotify(i) \/ FetchBegin(i) \/ FetchEnd(i)
  \/ \E l \in Leagues : SaveLeague(l)
  \/ ExtraFetch \/ PressSettings \/ PressScan \/ CopyItem \/ ScanLine \/ ScanPut \/ HandleMessage

Spec == Init /\ [][Next]_vars

(* ---- สิ่งที่ต้องเป็นจริงเสมอ ---- *)

\* ราคาในหน่วยความจำทุกหมวดเป็นของลีกที่ repo ใช้อยู่
PricesFromOneLeague == \A t \in Types : prices[t] # None => prices[t].league = repoLeague

\* ลีกที่ใช้ดึงราคา = ลีกที่หน้า Settings แสดง
LeagueMatchesSettings == repoLeague = cfgLeague

\* ลีกที่ผู้ใช้เลือกไม่ถูกทับ เว้นแต่ลีกนั้นจบแล้วจึงย้ายไปลีกถัดไป
UserChoiceKept == cfgLeague \in {chosen, Successor(chosen)}

\* ราคาทุกตัวที่โชว์บนจอเป็นของลีกที่หน้า Settings แสดง
ShownPricesMatchSettings == view = None \/ view.rows \subseteq {cfgLeague}

\* การดึงที่เริ่มก่อนไม่ทับราคาของการดึงที่เริ่มทีหลัง
NewestFetchWins ==
  [][\A t \in Types :
       repoLeague' = repoLeague /\ prices[t] # None /\ prices'[t] # None
         => prices'[t].ticket >= prices[t].ticket]_vars
=============================================================================
