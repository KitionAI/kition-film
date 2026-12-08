/**
 * Ratios at the display boundary. The document, the commands and the reads hold a ratio (0 to 1,
 * 1 = 100%; a pan -1 to 1, 1 = full right); a person sees and types the customary number (a
 * percentage; a pan of -100 to 100). The editor converts in these two functions and nowhere else.
 */
export const percentOf = (ratio: number) => ratio * 100

/** The ratio a shown percentage (or a pan of -100 to 100) stands for. */
export const ratioOf = (percent: number) => percent / 100
