---------------------------- MODULE LeaguePrices ----------------------------
(* โมเดลของ "ลีกกับราคา" ใน src/repository.rs และ src/app.rs

   หนึ่ง action ในไฟล์นี้ = หนึ่งช่วงที่ thread อื่นแทรกไม่ได้ในโค้ดจริง:
     - ช่วงที่ถือ PriceRepository::state หนึ่งครั้ง
     - Mailbox::send หนึ่งครั้ง
     - งานหนึ่งชิ้นบน thread หลัก. รวมเป็นก้อนเดียวได้เพราะ config, view และ ticket
       เป็นของ App ซึ่งอยู่บน thread หลัก และงานหนึ่งชิ้นเขียนลีกของ repo ไม่เกินครั้งเดียว

   last_good กับ snapshot ถูกเปลี่ยนพร้อมกันใต้ lock เดียวเสมอ จึงใช้ตัวแปรเดียว (prices) *)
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
  MaxRetry,      \* จำนวนรอบลองใหม่ของ thread เบื้องหลัง
  None,          \* ค่าว่าง (model value: ไม่เท่ากับค่าอื่นใด)
  Mutant         \* "none" หรือชื่อจุดที่จงใจทำพัง (ดูว่า property จับได้จริง)

Leagues == {Ended, Current, Other}
Successor(l) == IF l = Ended THEN Current ELSE None

VARIABLES
  repoLeague,    \* PriceRepository: snapshot.league
  cfgLeague,     \* App::config.league = ลีกที่หน้า Settings แสดง
  prices,        \* หมวด -> [league, ticket] ของข้อมูลที่ใช้อยู่ หรือ None
  started, published,
  worker,        \* thread -> [pc, old, new, league, ticket]
  queue,         \* App::events (เฉพาะข้อความที่เกี่ยวกับลีก/ราคา)
  action,        \* App::ticket
  view,          \* None หรือ [rows |-> ลีกของราคาทุกตัวที่โชว์อยู่]
  scan,          \* worker ของ F9: [pc, token, rows]; pc # "idle" = App::busy
  form,          \* None หรือ ลีกที่หน้า Settings แสดงตอนเปิด
  chosen,        \* ลีกที่ผู้ใช้เลือกเองครั้งล่าสุด (มีไว้ตรวจเท่านั้น ไม่มีในโค้ด)
  pending,       \* PriceRepository: หมวดที่รอลองใหม่ (state.retry)
  retries,
  saves, extras, shows

vars == <<repoLeague, cfgLeague, prices, started, published, worker, queue,
          action, view, scan, form, chosen, saves, extras, shows, pending, retries>>
repoVars == <<repoLeague, prices, pending>>
tkVars == <<cfgLeague, action, view, form, chosen>>
counters == <<saves, extras, shows>>

IdleWorker == [pc |-> "idle", old |-> None, new |-> None, league |-> None, ticket |-> 0, types |-> {}]
IdleScan == [pc |-> "idle", token |-> 0, rows |-> {}]
NoPrices == [t \in Types |-> None]

Init ==
  /\ repoLeague = Ended /\ cfgLeague = Ended
  /\ prices = NoPrices /\ started = 0 /\ published = 0
  \* App::new -> fetch(First, None)
  /\ worker = [i \in Workers |-> IF i = 1 THEN [IdleWorker EXCEPT !.pc = "restore"] ELSE IdleWorker]
  /\ queue = <<>> /\ action = 0 /\ view = None /\ scan = IdleScan /\ form = None /\ chosen = Ended
  /\ saves = 0 /\ extras = 0 /\ shows = 0 /\ pending = {} /\ retries = 0

(* ---- ส่วนที่ใช้ซ้ำ ---- *)

\* PriceRepository::set_league: ลีกเปลี่ยน = ล้างราคาใน lock เดียวกัน
SetRepoLeague(l) ==
  IF l = repoLeague THEN UNCHANGED repoVars
  ELSE /\ repoLeague' = l
       /\ prices' = IF Mutant = "keep_prices" THEN prices ELSE NoPrices
       /\ pending' = {}

StartWorker(pc) ==
  \E i \in Workers :
    /\ worker[i].pc = "idle"
    /\ \A j \in Workers : j < i => worker[j].pc # "idle"
    /\ worker' = [worker EXCEPT ![i] = [IdleWorker EXCEPT !.pc = pc]]

HasMessage(kind) == \E k \in 1..Len(queue) : queue[k].kind = kind

LeaguesIn(ts) == {prices[t].league : t \in {t \in ts : prices[t] # None}}

(* ---- thread ดึงราคา: App::fetch ---- *)

\* PriceRepository::restore: ไฟล์บนดิสก์เป็นของลีกไหนก็ได้ ใช้เมื่อตรงกับ repo และยังไม่มีการเผยแพร่
\* (เช็คกับเขียนอยู่ใน lock เดียว ส่วนการอ่านไฟล์ก่อนหน้านั้นไม่แตะ state)
Restore(i) ==
  /\ worker[i].pc = "restore"
  /\ worker' = [worker EXCEPT ![i].pc = "sync"]
  /\ \/ UNCHANGED prices
     \/ \E file \in Leagues, saved \in SUBSET Types :
          /\ file = repoLeague \/ Mutant = "restore_any_league"
          /\ published = 0
          /\ prices' = [t \in Types |-> IF t \in saved THEN [league |-> file, ticket |-> 0] ELSE None]
  /\ UNCHANGED <<repoLeague, pending, started, published, queue, scan, tkVars, counters, retries>>

\* check_leagues: ดึงรายชื่อลีกไม่ได้ หรืออ่านลีกของ repo แล้วหาลีกถัดไป
SyncRead(i) ==
  /\ worker[i].pc = "sync"
  /\ \/ worker' = [worker EXCEPT ![i].pc = "begin"]
     \/ LET new == Successor(repoLeague) IN
        worker' = IF new = None THEN [worker EXCEPT ![i].pc = "begin"]
                  ELSE [worker EXCEPT ![i].pc = "notify", ![i].old = repoLeague, ![i].new = new]
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, counters, retries>>

\* ส่ง Event::LeagueEnded แล้วจบ thread. ไม่เขียนลีกของ repo เอง
SyncNotify(i) ==
  /\ worker[i].pc = "notify"
  /\ queue' = Append(queue, [kind |-> "switched", old |-> worker[i].old, new |-> worker[i].new])
  /\ worker' = [worker EXCEPT ![i] = IdleWorker]
  /\ IF Mutant = "worker_switches" THEN SetRepoLeague(worker[i].new) ELSE UNCHANGED repoVars
  /\ UNCHANGED <<started, published, scan, tkVars, counters, retries>>

\* PriceRepository::fetch: lock ช่วงแรก (จำลีก + รับเลขลำดับ)
FetchBegin(i) ==
  /\ worker[i].pc = "begin"
  /\ started' = started + 1
  /\ worker' = [worker EXCEPT ![i].pc = "net", ![i].league = repoLeague, ![i].ticket = started + 1]
  /\ UNCHANGED <<repoVars, published, queue, scan, tkVars, counters, retries>>

\* PriceRepository::fetch: lock ช่วงหลัง. ok = หมวดที่ poe.ninja ตอบสำเร็จ
FetchEnd(i) ==
  LET me == worker[i]
      stale == \/ me.league # repoLeague /\ Mutant # "accept_old_league"
               \/ me.ticket < published /\ Mutant # "accept_late_fetch"
  IN
  /\ me.pc = "net"
  /\ worker' = [worker EXCEPT ![i] = IdleWorker]
  /\ IF stale THEN UNCHANGED <<prices, published, pending>>
     ELSE /\ published' = me.ticket
          /\ \E ok \in SUBSET Types :
               /\ prices' = [t \in Types |-> IF t \in ok THEN [league |-> me.league, ticket |-> me.ticket]
                                             ELSE prices[t]]
               \* หมวดที่พลาดอาจเป็น 4xx/429 จึงไม่ลองใหม่
               /\ \E again \in SUBSET (Types \ ok) : pending' = again
  /\ UNCHANGED <<repoLeague, started, queue, scan, tkVars, counters, retries>>

\* thread เบื้องหลัง (start_auto_refresh): เช็คลีกที่เคยพลาด (start_background) และ/หรือลองดึงใหม่
RetryStart ==
  /\ retries < MaxRetry /\ retries' = retries + 1
  /\ StartWorker("rbegin") \/ StartWorker("recheck")
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, counters>>

Recheck(i) ==
  /\ worker[i].pc = "recheck"
  /\ LET new == Successor(repoLeague) IN
     worker' = IF new = None THEN [worker EXCEPT ![i] = IdleWorker]
               ELSE [worker EXCEPT ![i].pc = "notify", ![i].old = repoLeague, ![i].new = new]
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, counters, retries>>

\* PriceRepository::retry: lock ช่วงแรก
RetryBegin(i) ==
  /\ worker[i].pc = "rbegin"
  /\ worker' = IF pending = {} \/ published # started THEN [worker EXCEPT ![i] = IdleWorker]
               ELSE [worker EXCEPT ![i].pc = "rnet", ![i].league = repoLeague, ![i].ticket = started,
                                   ![i].types = pending]
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, counters, retries>>

\* PriceRepository::retry: lock ช่วงหลัง
RetryEnd(i) ==
  LET me == worker[i]
      stale == \/ me.league # repoLeague /\ Mutant # "retry_old_league"
               \/ me.ticket # started /\ Mutant # "retry_over_newer"
  IN
  /\ me.pc = "rnet"
  /\ worker' = [worker EXCEPT ![i] = IdleWorker]
  /\ IF stale THEN UNCHANGED <<prices, pending>>
     ELSE \E ok \in SUBSET me.types :
            /\ prices' = [t \in Types |-> IF t \in ok THEN [league |-> me.league, ticket |-> me.ticket]
                                          ELSE prices[t]]
            /\ \E again \in SUBSET (me.types \ ok) : pending' = again
  /\ UNCHANGED <<repoLeague, started, published, queue, scan, tkVars, counters, retries>>

\* start_auto_refresh (ไม่เช็คลีก) หรือปุ่มดึงราคาใหม่ -> refetch (เช็คลีก)
ExtraFetch ==
  /\ extras < MaxExtra /\ extras' = extras + 1
  /\ StartWorker("begin") \/ StartWorker("sync")
  /\ UNCHANGED <<repoVars, started, published, queue, scan, tkVars, saves, shows, retries>>

(* ---- thread หลัก ---- *)

\* ปุ่ม Settings (F8): ผ่าน queue จึงเปิดหลังข้อความที่มาก่อนเสมอ
PressSettings ==
  /\ saves < MaxSaves /\ form = None /\ ~HasMessage("settings")
  /\ queue' = Append(queue, [kind |-> "settings"])
  /\ UNCHANGED <<repoVars, started, published, worker, scan, tkVars, counters, retries>>

\* เปิดโปรแกรมซ้ำ: App::run เปิดหน้า Settings ทันที แซงข้อความที่ค้างอยู่ได้
Relaunch ==
  /\ saves < MaxSaves /\ form = None
  /\ form' = cfgLeague
  /\ UNCHANGED <<repoVars, started, published, worker, queue, scan, cfgLeague, action, view, chosen, counters, retries>>

\* Form::save เมื่อผู้ใช้เปลี่ยนลีก: ปิดหน้าต่างแล้วส่ง SettingsEvent::Saved เข้าคิว
SaveLeague(l) ==
  /\ form # None /\ l # form
  /\ saves < MaxSaves /\ saves' = saves + 1
  /\ form' = None
  /\ queue' = Append(queue, [kind |-> "saved", league |-> l])
  /\ UNCHANGED <<repoVars, started, published, worker, scan, cfgLeague, action, view, chosen, extras, shows, retries>>

\* App::toggle_scan (F9): โชว์อยู่ = ซ่อน, ไม่งั้นเริ่มสแกน
PressScan ==
  /\ \/ /\ view # None
        /\ view' = None /\ action' = action + 1
        /\ UNCHANGED <<scan, shows>>
     \/ /\ view = None /\ scan.pc = "idle" /\ shows < MaxShows
        /\ shows' = shows + 1 /\ action' = action + 1
        /\ scan' = [pc |-> "read", token |-> action + 1, rows |-> {}]
        /\ UNCHANGED view
  /\ UNCHANGED <<repoVars, started, published, worker, queue, cfgLeague, form, chosen, saves, extras, retries>>

\* App::price_copied (Ctrl+C): อ่าน snapshot ครั้งเดียวแล้วโชว์ทันที
CopyItem ==
  /\ shows < MaxShows /\ shows' = shows + 1
  /\ action' = action + 1
  /\ \E t \in Types : view' = [rows |-> LeaguesIn({t})]
  /\ UNCHANGED <<repoVars, started, published, worker, queue, scan, cfgLeague, form, chosen, saves, extras, retries>>

\* worker ของ toggle_scan: อ่าน snapshot ครั้งเดียว แล้วตีราคาทุกบรรทัดจากชุดนั้น
ScanRead ==
  /\ scan.pc = "read"
  /\ scan' = [scan EXCEPT !.pc = "put", !.rows = LeaguesIn(Types)]
  /\ UNCHANGED <<repoVars, started, published, worker, queue, tkVars, counters, retries>>

ScanPut ==
  /\ scan.pc = "put"
  /\ queue' = Append(queue, [kind |-> "show", token |-> scan.token, rows |-> scan.rows])
  /\ scan' = IdleScan
  /\ UNCHANGED <<repoVars, started, published, worker, tkVars, counters, retries>>

\* App::run -> handle: หยิบข้อความแรกใน queue
HandleMessage ==
  /\ queue # <<>> /\ queue' = Tail(queue)
  /\ LET m == Head(queue) IN
     CASE m.kind = "settings" ->
            /\ form' = IF form = None THEN cfgLeague ELSE form
            /\ UNCHANGED <<repoVars, worker, cfgLeague, action, view, chosen>>
       [] m.kind = "saved" ->  \* App::apply_settings
            /\ cfgLeague' = m.league /\ SetRepoLeague(m.league) /\ chosen' = m.league
            /\ action' = action + 1 /\ view' = None
            /\ StartWorker("sync")
            /\ UNCHANGED form
       [] m.kind = "show" ->
            /\ view' = IF m.token = action \/ Mutant = "ignore_token" THEN [rows |-> m.rows] ELSE view
            /\ UNCHANGED <<repoVars, worker, cfgLeague, action, form, chosen>>
       [] m.kind = "switched" ->  \* App::leave_ended_league
            LET moved == repoLeague = m.old \/ Mutant = "overwrite_choice" IN
            /\ IF moved
               THEN /\ SetRepoLeague(m.new) /\ cfgLeague' = m.new
                    /\ IF Mutant = "keep_labels" THEN UNCHANGED <<view, action>>
                       ELSE view' = None /\ action' = action + 1
                    /\ StartWorker("begin")
               ELSE StartWorker("sync") /\ UNCHANGED <<repoVars, cfgLeague, view, action>>
            /\ UNCHANGED <<form, chosen>>
  /\ UNCHANGED <<started, published, scan, counters, retries>>

Next ==
  \/ \E i \in Workers : Restore(i) \/ SyncRead(i) \/ SyncNotify(i) \/ FetchBegin(i) \/ FetchEnd(i)
                        \/ Recheck(i) \/ RetryBegin(i) \/ RetryEnd(i)
  \/ RetryStart
  \/ \E l \in Leagues : SaveLeague(l)
  \/ ExtraFetch \/ PressSettings \/ Relaunch \/ PressScan \/ CopyItem \/ ScanRead \/ ScanPut \/ HandleMessage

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
