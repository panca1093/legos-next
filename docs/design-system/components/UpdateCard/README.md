# UpdateCard

The app update, as a small card floating beside the content (bottom right, above the status bar) and as a row in Settings; it never sits inside a page.

- Props: `latest`, `phase` available|installing|waiting|restarting|failed, `progress` (0–100 while installing), `floating` (the sticky card), `onUpdate` (Update and restart, or Retry), `onSkip` (`null` hides the close).
- Sticky: the floating card stays when the user changes page, until they update or close it. Closing skips that version only; a newer version shows the card again.
- Waiting: the update is ready and starts when the running work is finished. `onUpdate` stops the work now, `onSkip` cancels the update.
- No close while installing or restarting. A failure keeps the card with Retry.
- Settings always shows the installed version with *Check for updates* or *Update and restart*, so a closed card never hides an update.
- Elevation: the floating card is the one non-menu surface with `shadow-pop`, because it sits over content like a toast.
