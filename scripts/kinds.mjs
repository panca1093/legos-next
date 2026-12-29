// A line as it is shown: without HTML tags, signs such as `&nbsp;`, and the box of a task list.
export const plain = (line) => line.replace(/<\/?[a-z][^<>]*>|&\w+;/gi, '').replace(/\[[xX]\]/, '');

// The lines of a text that say `Kinds:`, in every form that people write.
export const kindsLines = (text) => text.split(/\r?\n/).filter((line) => /^[\W_]*(?:\d+[\W_]+)?Kinds[\W_]*:/i.test(plain(line)));
