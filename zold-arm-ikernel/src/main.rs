// SPDX-License-Identifier: GPL-3.0-or-later

use zold_arm_ikernel::runtime::Runtime;

fn main() {
    let rt = Runtime::new();
    rt.run();
}
