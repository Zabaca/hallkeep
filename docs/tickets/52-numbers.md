# 52. Numbers beside authentik

**Outcome:** "light" is a measured word.

## Build

- One script, on one Linux machine, both servers in containers with their documented setup, same data (1,000 people, 50 apps), each three times, middle value: memory idle and under load (every process, databases named apart), image size, time from start to first sign-in, sign-ins per second at one core, a front check's added time, time to the usable admin page and its size.
- The same for Hallkeep alone with 100,000 people.
- What was measured, with which versions and commands, so that someone who doubts it can repeat it. Where authentik is better it says so.
- Goal: under 100 MB idle for the program. What stands out is looked into and put right if it is cheap.
- **One address against a small server** (review of 10b): on two processors, 1200 connections that ask for a path that does not exist make a sign-in take up to 3 s, and 3500 up to 7 s. No line of ours is in the way, the processor is. Look for the cheapest way out for such a request, and say in the guide what a proxy in front should limit.

## Done when

The table is in `docs/numbers.md`, and a second agent ran the script and got values within a fifth.
