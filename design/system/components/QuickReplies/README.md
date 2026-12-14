# QuickReplies

The next options a chat offers after each agent turn that ends a step: small outline pills just above the `Composer`, 12px apart (space 3).

- Props: `options` `{label, onClick}` (two to four).
- They are shortcuts for typing: a click sends the label as the user's message. They never accept a proposal or an approval and never repeat a card's own buttons. An option already used in this chat is not offered again.
- Hidden while the agent is working. Used the same way in the opening chat and session chats.
