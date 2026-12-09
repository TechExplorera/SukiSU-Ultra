/* SPDX-License-Identifier: GPL-2.0 */
#ifndef __KSU_H_EXTENSION_KERNEL_TUNER
#define __KSU_H_EXTENSION_KERNEL_TUNER

#include <linux/types.h>

#include "uapi/extension.h"

int ksu_extension_kernel_tuner_io(u32 id, void __user *raw);
int ksu_extension_kernel_tuner_wipe(u32 id);
void ksu_kernel_tuner_exit(void);

#endif /* __KSU_H_EXTENSION_KERNEL_TUNER */
