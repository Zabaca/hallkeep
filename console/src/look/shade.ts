/** The shade of the screen that the view shows the page on. */
export type Shade = "light" | "dark";

/**
 * The page as a screen of this shade draws it, whatever the screen that it is looked at on. Its colours
 * follow `data-theme` (tokens.css). The two pictures follow the browser's own setting, which nothing
 * outside can set for one frame, so what asks for it is answered here. What anybody wrote stands escaped
 * in the page, so no tag in it is theirs.
 */
export const shaded = (page: string, shade: Shade): string => {
  const dark = shade === "dark";
  return (
    page
      .replace("<html", `<html data-theme="${shade}"`)
      .replaceAll('media="(prefers-color-scheme: dark)"', `media="${dark ? "all" : "not all"}"`)
      // A picture for dark screens alone, where there is no other.
      .replaceAll(
        'class="look-picture dark-only"',
        dark ? 'class="look-picture"' : 'class="look-picture" hidden',
      )
  );
};
