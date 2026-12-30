import type { Directive } from "vue";

export const vModal: Directive<HTMLDialogElement> = {
  mounted(dialog) {
    if (!dialog.open) dialog.showModal();
  },
};
