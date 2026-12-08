/**
 * The Project panel's built-in columns: the key the engine reads, writes and answers
 * (`project.items`' cells, `project.columns.*`, `project.sort`, the column preference) and the label
 * a person reads. A metadata field a person added is a column named by the field's own name, which
 * is also its label.
 */
export const COLUMN_LABELS: Readonly<Record<string, string>> = {
  name: 'Name',
  label: 'Label',
  mediaType: 'Media Type',
  frameRate: 'Frame Rate',
  mediaStart: 'Media Start',
  mediaEnd: 'Media End',
  mediaDuration: 'Media Duration',
  videoInPoint: 'Video In Point',
  videoOutPoint: 'Video Out Point',
  videoDuration: 'Video Duration',
  audioInPoint: 'Audio In Point',
  audioOutPoint: 'Audio Out Point',
  audioDuration: 'Audio Duration',
  subclipStart: 'Subclip Start',
  subclipEnd: 'Subclip End',
  videoInfo: 'Video Info',
  videoCodec: 'Video Codec',
  audioInfo: 'Audio Info',
  audioCodec: 'Audio Codec',
  colorSpace: 'Color Space',
  videoUsage: 'Video Usage',
  audioUsage: 'Audio Usage',
  status: 'Status',
  proxy: 'Proxy',
  filePath: 'File Path',
  fileSize: 'File Size',
  dateCreated: 'Date Created',
  good: 'Good',
  description: 'Description',
  scene: 'Scene',
  shot: 'Shot',
  logNote: 'Log Note',
  comment: 'Comment',
  tapeName: 'Tape Name',
  client: 'Client',
  cameraAngle: 'Camera Angle',
}

/** The Name column's key: always shown, first. */
export const NAME_COLUMN = 'name'

/** What a person reads for the column `key` (in English; the caller translates a built-in's label). */
export const columnLabel = (key: string): string => (Object.hasOwn(COLUMN_LABELS, key) ? COLUMN_LABELS[key] : key)

/** Whether `key` names a built-in column (its label is then translated; a field's name is not). */
export const builtinColumn = (key: string): boolean => Object.hasOwn(COLUMN_LABELS, key)

/** The column `key` as shown: a built-in's label translated by `phrase`, a field's own name as it is. */
export const columnText = (key: string, phrase: (english: string) => string): string => (builtinColumn(key) ? phrase(columnLabel(key)) : key)
