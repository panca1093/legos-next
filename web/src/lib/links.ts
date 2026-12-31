/** The address that `written` begins with, without the marks that belong to the sentence around it. */
export function linkIn(written: string): string {
  let link = /^https?:\/\/[^\s<>"'`|]+/i.exec(written)?.[0] ?? '';
  for (;;) {
    const last = link.at(-1);
    const closes = last === ')' && link.split(')').length > link.split('(').length;
    if (!closes && !/[.,;:!?*\]}…]$/.test(link)) break;
    link = link.slice(0, -1);
  }
  return /^https?:\/\/[^/?#]/i.test(link) ? link : '';
}
