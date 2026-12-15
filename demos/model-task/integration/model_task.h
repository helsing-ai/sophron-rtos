// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The C interface between the Rust shell of the controller task and the C++ model. Only plain C
// types cross the boundary, and the C++ makes no system call (SPH-AC-045). A model that Simulink
// Embedded Coder generates replaces `airspeed_ctrl` behind this interface: change `model_task.cpp`
// and the source list of `build.rs`, and keep this header.
#ifndef MODEL_TASK_H
#define MODEL_TASK_H

#ifdef __cplusplus
extern "C" {
#endif

struct model_input {
  double v_tas_cmd_m_s;
  double v_tas_m_s;
  double h_agl_m;
  double mass_kg;
};

struct model_output {
  double thrust_frac;
  double v_err_m_s;
  double integrator_n;
};

// Constructs the model in static storage and runs its initialize function.
void model_initialize(void);

// Runs one model step at the fixed rate of the model, 100 Hz.
void model_step(const struct model_input *input, struct model_output *output);

// Defects in C++ code, for the demonstration of the containment of the task.
void model_defect_wild_write(void);
void model_defect_endless_loop(void);

#ifdef __cplusplus
}
#endif

#endif
