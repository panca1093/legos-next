# Shell

The parts around a chat: status bar, account menu, Explorer, and the lists of branches.

## Sub-features

- `SHL-1` The status bar shows each engine as icon and percent, with its name on hover. In the meter an engine that reports nothing does not expand.
- `SHL-2` **Forget** in the node switch asks first. *Keep* changes nothing; *Forget* removes the node from this device, revokes this device on the server (`ONB-6`) and goes to the next node or to pairing.
- `SHL-3` The account menu shows initials, name and node; its icon goes round Light, Dark and System; a click outside or Escape closes it.
- `SHL-4` The Explorer shows repo, branch and changed files on one line. With several branches the branch opens a menu, and a choice shows the files of that branch.
- `SHL-5` Every list of branches stays inside the window, scrolls, and opens at the chosen one: new session, Explorer, terminal header.

## Driving it by hand

Launch with `--sample`. In light and dark:

- `SHL-1`: answer `GET /usage` in the browser with made-up engines, because the fake engine reports none.
- `SHL-2`: Keep, then Forget. Again with the server stopped: Forget still works.
- `SHL-3`: save a name with `PUT /home/name` first.
- `SHL-4`, `SHL-5`: make 40 branches in the sample repository, use a window 760 pixels high, and click the first and the last branch.
