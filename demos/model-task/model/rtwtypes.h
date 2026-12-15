// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The fixed-width types of the model interface, with the names that Simulink Embedded Coder uses
// (`real_T`, `boolean_T`), so that a generated model can replace `airspeed_ctrl` behind the same
// adapter. This header is written for Sophron; it is not generated code.
#ifndef RTWTYPES_H
#define RTWTYPES_H

typedef double real_T;
typedef bool boolean_T;
typedef char char_T;

#endif
