/**
 * Ratios at the display boundary. The document, the commands and the reads hold a ratio (0 to 1,
 * 1 = 100%; a pan -1 to 1, 1 = full right); a person sees and types the customary number (a
 * percentage; a pan of -100 to 100). The editor converts in these two functions and nowhere else.
 */
/** The percentage (or pan of -100 to 100) a ratio is shown as, to a millionth (0.2 shows 20, not 20.000000000000004). */
export const percentOf = (ratio: number) => Math.round(ratio * 100 * 1e6) / 1e6

/** The ratio a shown percentage (or a pan of -100 to 100) stands for. */
export const ratioOf = (percent: number) => percent / 100
