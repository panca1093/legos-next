// The lines of a text that say `Kinds:`, in every form that people write.
export const kindsLines = (text) => text.split(/\r?\n/).filter((line) => /^[\W_]*(?:\d+[\W_]+)?Kinds[\W_]*:/i.test(line));
