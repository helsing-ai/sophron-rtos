// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The airspeed controller of `airspeed_ctrl.h`. It is written for Sophron as a stand-in for a
// generated model, and uses only what generated code of this kind uses: `double` arithmetic, a
// lookup table with interpolation, and `std::fmax` and `std::fmin` from <cmath>.
#include "airspeed_ctrl.h"
#include <cmath>

real_T airspeed_integ_ic_N = 0.0;

namespace {

// The rate of the model.
constexpr real_T sample_time_s = 1.0 / 100.0;
// The largest thrust in newtons that a fraction of 1 gives.
constexpr real_T max_thrust_N = 15.0;
// The gains of the error: proportional in newtons per m/s, integral in newtons per m.
constexpr real_T kp_N_s_m = 2.0;
constexpr real_T ki_N_m = 0.4;

// The air density in kg/m^3 against the height in metres (ISA), for the drag feed-forward.
constexpr int table_points = 5;
constexpr real_T height_table_m[table_points] = {0.0, 1000.0, 2000.0, 3000.0, 4000.0};
constexpr real_T density_table_kg_m3[table_points] = {1.225, 1.112, 1.007, 0.909, 0.819};
// The drag area S Cd in m^2.
constexpr real_T drag_area_m2 = 0.02;

// A one-dimensional lookup with linear interpolation and clipping at the ends, as the lookup
// blocks of a generated model give.
real_T lookup_clipped(real_T x, const real_T *breakpoints, const real_T *values, int count)
{
  if (x <= breakpoints[0]) {
    return values[0];
  }
  if (x >= breakpoints[count - 1]) {
    return values[count - 1];
  }
  int index = 0;
  while (x > breakpoints[index + 1]) {
    index = index + 1;
  }
  const real_T fraction = (x - breakpoints[index]) / (breakpoints[index + 1] - breakpoints[index]);
  return values[index] + fraction * (values[index + 1] - values[index]);
}

}  // namespace

airspeed_ctrl::airspeed_ctrl() : airspeed_ctrl_U(), airspeed_ctrl_Y(), airspeed_ctrl_DW() {}

airspeed_ctrl::~airspeed_ctrl() {}

void airspeed_ctrl::initialize()
{
  airspeed_ctrl_DW.Integrator_DSTATE = airspeed_integ_ic_N;
  airspeed_ctrl_DW.Saturated_DSTATE = false;
}

void airspeed_ctrl::step()
{
  const real_T error_m_s = airspeed_ctrl_U.V_tas_cmd_m_s - airspeed_ctrl_U.V_tas_m_s;
  const real_T density =
      lookup_clipped(airspeed_ctrl_U.h_agl_m, height_table_m, density_table_kg_m3, table_points);
  const real_T speed = airspeed_ctrl_U.V_tas_cmd_m_s;
  const real_T drag_N = 0.5 * density * speed * speed * drag_area_m2;
  // Conditional integration: the integrator holds while the output saturated in the direction of
  // the error.
  if (!airspeed_ctrl_DW.Saturated_DSTATE) {
    airspeed_ctrl_DW.Integrator_DSTATE += ki_N_m * error_m_s * sample_time_s;
  }
  const real_T demand_N = drag_N + kp_N_s_m * error_m_s + airspeed_ctrl_DW.Integrator_DSTATE;
  const real_T fraction = demand_N / max_thrust_N;
  const real_T saturated = std::fmin(std::fmax(fraction, 0.0), 1.0);
  airspeed_ctrl_DW.Saturated_DSTATE =
      (saturated != fraction) && ((fraction > 1.0) == (error_m_s > 0.0));
  airspeed_ctrl_Y.thrust_frac = saturated;
  airspeed_ctrl_Y.V_err_m_s = error_m_s;
  airspeed_ctrl_Y.integrator_N = airspeed_ctrl_DW.Integrator_DSTATE;
}
