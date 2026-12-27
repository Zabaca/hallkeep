// Puts the reader's own time where the page has that of Greenwich. It runs while the page is read, before what
// it changes is drawn, so that nothing moves. Without it the page says UTC.

// In a block of its own, because the names of all scripts of a page are one list.
{
  const toDay = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" });
  const toMinute = new Intl.DateTimeFormat("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
  const all = document.getElementsByTagName("time");
  let done = 0;

  /** Something comes after it, so all of it is there. */
  const isWhole = (node) =>
    node !== null && (node.nextSibling !== null || isWhole(node.parentNode));

  const change = (isRead) => {
    for (; done < all.length; done += 1) {
      const time = all[done];
      if (!isRead && !isWhole(time)) return;
      const at = new Date(time.dateTime);
      const day = toDay.format(at);
      time.textContent = time.dataset.to === "minute" ? `${day} at ${toMinute.format(at)}` : day;
    }
  };

  const reading = new MutationObserver(() => change(false));
  reading.observe(document, { childList: true, subtree: true });
  document.addEventListener("DOMContentLoaded", () => {
    reading.disconnect();
    change(true);
  });
}
