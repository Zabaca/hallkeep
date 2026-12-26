# 52. Numbers beside authentik

**Outcome:** "light" is a measured word.

## Build

- One script, on one Linux machine, both servers in containers with their documented setup, same data (1,000 people, 50 apps), each three times, middle value: memory idle and under load (every process, databases named apart), image size, time from start to first sign-in, sign-ins per second at one core, a front check's added time, time to the usable admin page and its size.
- The same for Hallkeep alone with 100,000 people.
- What was measured, with which versions and commands, so that someone who doubts it can repeat it. Where authentik is better it says so.
- Goal: under 100 MB idle for the program. What stands out is looked into and put right if it is cheap.
- **One address that floods a path that does not exist** (review of 10b): 1200 connections make a sign-in take up to 3 s on two processors, 3500 up to 7 s, and with 12 processors still 2.7 to 4.6 s, though made-up keys at the same rate cost others 0.5 s at most. So it is not the processor alone, and the cause is not known. Find it, make the way out for such a request as cheap as the others, and say in the guide what a proxy in front should limit.
- **What a decision costs Postgres** (left by 11): 78 people who sign in and open an app twice, with one processor for Postgres, take 6.2 to 6.5 s, and took 4.8 to 5.1 s before 11 (two runs each); with processors to spare both take 0.24 s. It is what each decision asks of the admission, over some thirty statements, and no single one stands out. Look at whether fewer round trips do the same.
- **Large organizations and files** (left by 16): with 3000 apps an organization can no longer be exported, and the next plan is told `plan_too_large` with advice that does not help there (2000 worked; the cause is not known). 12 new groups of 4900 people each end in `plan_too_long` after 8 s. The program keeps the memory it once took: 783 MB, 20 s after the last of many large files.

## Done when

The table is in `docs/numbers.md`, and a second agent ran the script and got values within a fifth.
